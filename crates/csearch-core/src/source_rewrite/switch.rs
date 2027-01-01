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
    if switch.dfs().any(|n| n.kind().starts_with("preproc")) {
        return None;
    }
    let (groups, trailing_breaks) = groups_of(&switch.field("body")?)?;
    if has_own_break(switch, &trailing_breaks) || has_nested_label(switch) {
        return None;
    }
    let default = groups.iter().find(|g| g.is_default);
    let cases: Vec<&Group> = groups.iter().filter(|g| !g.is_default).collect();
    // A lone `default` would become a bare block, which the lowering does not support.
    if cases.is_empty() {
        return None;
    }
    let mut b = Builder { text, out: String::new(), copies: Vec::new() };
    for (i, group) in cases.iter().enumerate() {
        b.out.push_str(if i == 0 { "if (" } else { " else { if (" });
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
        b.out.push_str(" else ");
        b.block(&group.body);
    }
    // Each later case sits in its own braced `else`, which is the form the brace phase would give it.
    b.out.push_str(&" }".repeat(cases.len().saturating_sub(1)));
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

/// True when a `break` other than the ones in `allowed` targets `switch` itself.
fn has_own_break(switch: &N<'_>, allowed: &[usize]) -> bool {
    switch.dfs().any(|n| {
        n.kind() == "break_statement"
            && !allowed.contains(&n.node_id())
            && n.ancestors()
                .find(|a| matches!(a.kind().as_ref(), "for_statement" | "while_statement" | "do_statement" | "switch_statement"))
                .is_some_and(|a| a.node_id() == switch.node_id())
    })
}

/// True when a `case` or `default` label of `switch` sits deeper than the switch body.
fn has_nested_label(switch: &N<'_>) -> bool {
    let body_id = switch.field("body").map(|b| b.node_id());
    switch.dfs().any(|n| {
        n.kind() == "case_statement"
            && n.parent().map(|p| p.node_id()) != body_id
            && n.ancestors().find(|a| a.kind() == "switch_statement").is_some_and(|a| a.node_id() == switch.node_id())
    })
}

/// Splits a switch body into groups, plus the ids of the trailing `break`s it dropped, or `None`
/// when a group is not `break`-terminated or is not simple.
fn groups_of(body: &N<'_>) -> Option<(Vec<Group>, Vec<usize>)> {
    let cases: Vec<N<'_>> =
        body.children().filter(|c| !matches!(c.kind().as_ref(), "{" | "}" | "comment")).collect();
    let mut trailing_breaks = Vec::new();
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
        let stmts: Vec<N<'_>> = case.children().skip(colon + 1).filter(|c| c.kind() != "comment").collect();
        let is_last = i + 1 == cases.len();
        if stmts.is_empty() && !is_last {
            continue;
        }
        // A declaration is in scope for the later groups in C, but not once each group is a block.
        if !is_last && stmts.iter().any(|s| s.kind() == "declaration") {
            return None;
        }
        let ends_in_break = stmts.last().is_some_and(|s| s.kind() == "break_statement");
        if !ends_in_break && !is_last {
            return None;
        }
        if ends_in_break {
            trailing_breaks.push(stmts[stmts.len() - 1].node_id());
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
    Some((groups, trailing_breaks))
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
        assert!(out.contains("if (a == 1) { g(); } else { if (a == 2) { h(); } else { k(); } }"), "{out}");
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
        assert!(out.contains("if (a == 1 || a == 2 || a == 3) { g(); } else { if (a == 4) { h(); } }"), "{out}");
    }

    #[test]
    fn default_in_the_middle_moves_last() {
        let out = in_switch("case 1: g(); break; default: h(); break; case 2: k(); break;");
        assert!(out.contains("if (a == 1) { g(); } else { if (a == 2) { k(); } else { h(); } }"), "{out}");
    }

    #[test]
    fn a_switch_without_default_has_no_final_else() {
        let out = in_switch("case 1: g(); break; case 2: h(); break;");
        assert!(out.contains("if (a == 1) { g(); } else { if (a == 2) { h(); } } return 0; }"), "{out}");
    }

    #[test]
    fn the_last_group_may_omit_its_break() {
        let out = in_switch("case 1: g(); break; case 2: h();");
        assert!(out.contains("else { if (a == 2) { h(); } }"), "{out}");
        assert!(!out.contains("switch"), "{out}");
    }

    #[test]
    fn a_lone_default_is_left_alone() {
        // A bare block would lower to `Unsupported Compound`, so nothing is gained.
        for cases in ["default: g(); break;", "default: g();"] {
            assert!(in_switch(cases).contains("switch (a)"));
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

    #[test]
    fn a_break_under_an_if_leaves_the_switch() {
        let out = in_switch("case 1: if (c) break; g(); break;");
        assert!(out.contains("switch (a)"), "{out}");
    }

    #[test]
    fn a_break_that_is_not_the_last_statement_leaves_the_switch() {
        let out = in_switch("case 1: g(); break; h(); break;");
        assert!(out.contains("switch (a)"), "{out}");
    }

    #[test]
    fn a_break_inside_a_nested_loop_does_not_block() {
        let out = in_switch("case 1: while (c) { break; } g(); break;");
        assert!(!out.contains("switch"), "{out}");
    }

    #[test]
    fn ineligible_shapes_are_left_byte_identical() {
        for cases in [
            "case 1: g(); case 2: h(); break;",
            "case A+1: g(); break;",
            "case (1): g(); break;",
            "case 1: default: g(); break;",
            "",
            "case 1:\n#if X\n g();\n#endif\n break;",
        ] {
            let src = format!("int f(int a) {{ switch (a) {{ {cases} }} return 0; }}");
            let start = src.find("switch").unwrap();
            let tail = &src[start..src.rfind("return").unwrap()];
            assert!(rewritten(&src).contains(tail), "changed: {src}");
        }
    }

    #[test]
    fn a_nested_switch_is_rewritten() {
        let out = in_switch("case 1: switch (b) { case 2: g(); break; } break;");
        assert!(!out.contains("switch") && out.contains("if (b == 2)"), "{out}");
    }

    #[test]
    fn a_switch_in_an_unbraced_if_is_rewritten() {
        let out = squash(&rewritten("int f(int a, int c) { if (c) switch (a) { case 1: g(); break; } return 0; }"));
        assert!(!out.contains("switch"), "{out}");
    }

    #[test]
    fn a_comment_between_cases_does_not_break_the_chain() {
        let out = rewritten("int f(int a) { switch (a) { case 1: g(); break; /* x */ case 2: h(); break; // y\n } return 0; }");
        assert!(!out.contains("switch"), "{out}");
        assert_eq!(rewritten(&out), out);
    }

    #[test]
    fn a_negative_label_is_a_condition() {
        let out = in_switch("case -1: g(); break;");
        assert!(out.contains("if (a == -1) { g(); }") && !out.contains("switch"), "{out}");
    }

    #[test]
    fn a_declaration_in_a_non_last_group_leaves_the_switch() {
        // The declaration stays in scope for the later group in C, but not once each group is a block.
        for src in [
            "int f(int a) { int x = 5; switch (a) { case 1: g(); int x = 1; break; case 2: x = 2; h(x); break; } return x; }",
            "int f(int a) { switch (a) { case 1: g(); int y; break; case 2: y = 2; break; } return 0; }",
        ] {
            assert!(squash(&rewritten(src)).contains("switch (a)"), "{src}");
        }
    }

    #[test]
    fn a_declaration_in_the_last_group_is_fine() {
        let out = in_switch("case 1: g(); break; case 2: int y = 1; h(y);");
        assert!(!out.contains("switch"), "{out}");
    }

    #[test]
    fn a_case_label_nested_in_a_body_leaves_the_switch() {
        let out = in_switch("case 0: if (a) { case 1: g(); } break; case 2: h(); break;");
        assert!(out.contains("switch (a)"), "{out}");
    }
}
