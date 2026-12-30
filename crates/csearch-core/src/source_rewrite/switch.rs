//! Rewrites a `switch` over an identifier into an `if`/`else if`/`else` chain.
use std::ops::Range;

use ast_grep_core::tree_sitter::{LanguageExt, StrDoc};
use ast_grep_core::Node;
use ast_grep_language::SupportLang;

use super::{touches_error, PendingEdit};
use crate::span::CopySegment;

type N<'a> = Node<'a, StrDoc<SupportLang>>;

/// One `case` or `default` and the statements that run for it.
struct Group {
    /// The label's value (`None` for `default`).
    label: Option<Range<usize>>,
    /// The statements without the trailing `break;`.
    body: Range<usize>,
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
    // A lone `default` and a `default` that is not last are handled later.
    let (last, cases) = groups.split_last()?;
    if last.label.is_some() || cases.is_empty() || cases.iter().any(|g| g.label.is_none()) {
        return None;
    }
    let mut out = String::new();
    let mut copies = Vec::new();
    let mut copy = |out: &mut String, range: &Range<usize>| {
        let new_start = out.len();
        out.push_str(&text[range.clone()]);
        copies.push(CopySegment { new_start, new_end: out.len(), old_start: range.start });
    };
    for (i, group) in cases.iter().enumerate() {
        out.push_str(if i == 0 { "if (" } else { " else if (" });
        copy(&mut out, &var.range());
        out.push_str(" == ");
        copy(&mut out, group.label.as_ref()?);
        out.push_str(") { ");
        copy(&mut out, &group.body);
        out.push_str(" }");
    }
    out.push_str(" else { ");
    copy(&mut out, &last.body);
    out.push_str(" }");
    let range = switch.range();
    Some(PendingEdit { start: range.start, end: range.end, text: out, copies })
}

/// Splits a switch body into groups, or `None` when a group is not `break`-terminated or is not simple.
fn groups_of(body: &N<'_>) -> Option<Vec<Group>> {
    let mut groups = Vec::new();
    for case in body.children().filter(|c| c.kind() != "{" && c.kind() != "}") {
        if case.kind() != "case_statement" {
            return None;
        }
        let label = match case.field("value") {
            Some(v) if matches!(v.kind().as_ref(), "number_literal" | "char_literal" | "identifier") => Some(v.range()),
            Some(_) => return None,
            None => None,
        };
        let colon = case.children().position(|c| c.kind() == ":")?;
        let stmts: Vec<N<'_>> = case.children().skip(colon + 1).collect();
        let (brk, rest) = stmts.split_last()?;
        if brk.kind() != "break_statement" || rest.is_empty() {
            return None;
        }
        let body = rest[0].range().start..rest[rest.len() - 1].range().end;
        groups.push(Group { label, body });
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
}
