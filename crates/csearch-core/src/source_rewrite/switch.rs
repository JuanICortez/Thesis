//! Rewrites a `switch` over an identifier into an `if`/`else if`/`else` chain.
use std::ops::Range;

use ast_grep_core::tree_sitter::{LanguageExt, StrDoc};
use ast_grep_core::Node;
use ast_grep_language::SupportLang;

use super::{touches_error, PendingEdit};
use crate::span::CopySegment;

type N<'a> = Node<'a, StrDoc<SupportLang>>;

/// One run of stacked labels and the statements that run for them.
struct Group {
    /// The values of the `case` labels (empty for `default`).
    labels: Vec<Range<usize>>,
    is_default: bool,
    /// The statements without the trailing `break;`, or `None` when there are none.
    body: Option<Range<usize>>,
}

/// Returns one edit per outermost `switch` that can be rewritten.
pub(super) fn find_switch_edits(text: &str) -> Vec<PendingEdit> {
    let root = SupportLang::C.ast_grep(text);
    root.root()
        .dfs()
        .filter(|n| n.kind() == "switch_statement" && !touches_error(n))
        .filter_map(|n| rewrite(&n, text))
        .collect()
}

/// Builds the edit that replaces `switch` with a chain, or `None` when its shape is not supported.
fn rewrite(switch: &N<'_>, text: &str) -> Option<PendingEdit> {
    let cond = switch.field("condition")?;
    let mut inner = cond.named_children();
    let var = inner.next().filter(|v| v.kind() == "identifier" && inner.next().is_none())?;
    let groups = groups_of(&switch.field("body")?)?;
    let default = groups.iter().find(|g| g.is_default);
    let cases: Vec<&Group> = groups.iter().filter(|g| !g.is_default).collect();
    if groups.is_empty() {
        return None;
    }
    let mut b = Builder { text, out: String::new(), copies: Vec::new() };
    for (i, group) in cases.iter().enumerate() {
        b.out.push_str(if i == 0 { "if (" } else { " else if (" });
        for (j, label) in group.labels.iter().enumerate() {
            if j > 0 {
                b.out.push_str(" || ");
            }
            b.copy(&var.range());
            b.out.push_str(" == ");
            b.copy(label);
        }
        b.out.push_str(") ");
        b.block(&group.body);
    }
    if let Some(group) = default {
        b.out.push_str(if cases.is_empty() { "" } else { " else " });
        b.block(&group.body);
    }
    let range = switch.range();
    Some(PendingEdit { start: range.start, end: range.end, text: b.out, copies: b.copies })
}

/// The replacement text under construction and the copy segments recorded so far.
struct Builder<'t> {
    text: &'t str,
    out: String,
    copies: Vec<CopySegment>,
}

impl Builder<'_> {
    /// Appends a verbatim copy of `range` of the source and records it.
    fn copy(&mut self, range: &Range<usize>) {
        let new_start = self.out.len();
        self.out.push_str(&self.text[range.clone()]);
        self.copies.push(CopySegment { new_start, new_end: self.out.len(), old_start: range.start });
    }

    /// Appends `{ body }`, with the body copied when there is one.
    fn block(&mut self, body: &Option<Range<usize>>) {
        self.out.push_str("{ ");
        if let Some(range) = body {
            self.copy(range);
        }
        self.out.push_str(" }");
    }
}

/// Splits a switch body into groups, or `None` when a group is not `break`-terminated or is not simple.
fn groups_of(body: &N<'_>) -> Option<Vec<Group>> {
    let cases: Vec<N<'_>> = body.children().filter(|c| c.kind() != "{" && c.kind() != "}").collect();
    let mut groups = Vec::new();
    let mut labels = Vec::new();
    let mut has_default = false;
    for (i, case) in cases.iter().enumerate() {
        if case.kind() != "case_statement" {
            return None;
        }
        match case.field("value") {
            Some(v) if matches!(v.kind().as_ref(), "number_literal" | "char_literal" | "identifier") => {
                labels.push(v.range())
            }
            Some(_) => return None,
            None => has_default = true,
        }
        let colon = case.children().position(|c| c.kind() == ":")?;
        let stmts: Vec<N<'_>> = case.children().skip(colon + 1).collect();
        let is_last = i + 1 == cases.len();
        if stmts.is_empty() && !is_last {
            continue;
        }
        let ends_in_break = stmts.last().is_some_and(|s| s.kind() == "break_statement");
        if !ends_in_break && !is_last {
            return None;
        }
        let kept = if ends_in_break { &stmts[..stmts.len() - 1] } else { &stmts[..] };
        let body = kept.first().zip(kept.last()).map(|(f, l)| f.range().start..l.range().end);
        // A `default` stacked with `case` labels is not handled.
        if has_default && !labels.is_empty() {
            return None;
        }
        groups.push(Group { labels: std::mem::take(&mut labels), is_default: has_default, body });
        has_default = false;
    }
    Some(groups)
}

#[cfg(test)]
mod tests {
    use crate::source_rewrite::rewrite_source;
    use crate::span::Span;

    fn rewritten(src: &str) -> String {
        rewrite_source(src).text
    }

    fn squash(s: &str) -> String {
        s.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    fn span_of(text: &str, needle: &str) -> Span {
        let start = text.find(needle).unwrap();
        Span::new(start, start + needle.len())
    }

    const SIMPLE: &str =
        "int f(int a) { switch (a) { case 1: g(); break; case 2: h(); break; default: k(); break; } return 0; }";

    #[test]
    fn a_break_terminated_switch_with_default_becomes_an_if_chain() {
        let out = squash(&rewritten(SIMPLE));
        assert!(out.contains("if (a == 1) { g(); } else if (a == 2) { h(); } else { k(); }"), "{out}");
        assert!(!out.contains("switch"), "{out}");
    }

    #[test]
    fn a_copied_body_maps_back_exactly() {
        let out = rewrite_source(SIMPLE);
        for needle in ["g();", "k();"] {
            let original = out.map.to_original(span_of(&out.text, needle));
            assert_eq!(original.slice(SIMPLE), needle);
        }
        let whole = out.map.to_original(span_of(&out.text, "if ("));
        assert_eq!(whole.slice(SIMPLE), "switch (a) { case 1: g(); break; case 2: h(); break; default: k(); break; }");
    }

    #[test]
    fn switch_on_a_non_identifier_is_left_alone() {
        let src = "int f(int a) { switch (a++) { case 1: g(); break; } return 0; }";
        assert!(rewritten(src).contains("switch (a++) { case 1: g(); break; }"));
    }

    fn in_switch(cases: &str) -> String {
        squash(&rewritten(&format!("int f(int a) {{ switch (a) {{ {cases} }} return 0; }}")))
    }

    #[test]
    fn stacked_labels_become_one_condition() {
        let out = in_switch("case 1: case 2: g(); break; default: h(); break;");
        assert!(out.contains("if (a == 1 || a == 2) { g(); } else { h(); }"), "{out}");
        let out = in_switch("case 1: case 2: case 3: g(); break; case 4: h(); break;");
        assert!(out.contains("if (a == 1 || a == 2 || a == 3) { g(); } else if (a == 4) { h(); }"), "{out}");
    }

    #[test]
    fn default_in_the_middle_moves_last() {
        let out = in_switch("case 1: g(); break; default: h(); break; case 2: k(); break;");
        assert!(out.contains("if (a == 1) { g(); } else if (a == 2) { k(); } else { h(); }"), "{out}");
    }

    #[test]
    fn a_switch_without_default_has_no_final_else() {
        let out = in_switch("case 1: g(); break; case 2: h(); break;");
        assert!(out.contains("if (a == 1) { g(); } else if (a == 2) { h(); }"), "{out}");
        assert!(!out.contains("else {"), "{out}");
    }

    #[test]
    fn the_last_group_may_omit_its_break() {
        let out = in_switch("case 1: g(); break; case 2: h();");
        assert!(out.contains("else if (a == 2) { h(); }"), "{out}");
        assert!(!out.contains("switch"), "{out}");
    }

    #[test]
    fn a_lone_default_becomes_a_block() {
        for cases in ["default: g(); break;", "default: g();"] {
            let out = in_switch(cases);
            assert!(out.contains("{ g(); }") && !out.contains("switch"), "{out}");
        }
    }

    #[test]
    fn char_and_enum_labels_are_conditions() {
        let out = in_switch("case 'x': g(); break; case K: h(); break;");
        assert!(out.contains("a == 'x'") && out.contains("a == K"), "{out}");
    }

    #[test]
    fn a_case_with_only_a_break_gets_an_empty_block() {
        let out = in_switch("case 1: break; default: g(); break;");
        assert!(out.contains("if (a == 1) { } else { g(); }"), "{out}");
    }
}
