//! Rewrites C text with built-in ast-grep rules before translation, keeping a map back to the original spans.

mod expand;
mod rules;
mod switch;

#[cfg(test)]
mod rule_tests;

use ast_grep_core::tree_sitter::{LanguageExt, StrDoc};
use ast_grep_language::SupportLang;

use expand::expand;
use rules::CompiledRule;
use crate::span::{CopySegment, EditRecord, SpanMap};

const MAX_ROUNDS: usize = 128;

/// The result of rewriting a source text.
pub struct Rewritten {
    pub text: String,
    pub map: SpanMap,
    /// False when a phase hit the round limit before running out of matches.
    pub reached_fixed_point: bool,
}

/// Rewrites `src` with every built-in rule, in phases, and returns the new text with its span map.
/// A match that lies in or contains a syntax error is left as it is.
pub fn rewrite_source(src: &str) -> Rewritten {
    let mut out = Rewritten { text: src.to_string(), map: SpanMap::identity(), reached_fixed_point: true };
    for (i, phase) in rules::phases().iter().enumerate() {
        let (text, map, done) = run_phase(&out.text, phase);
        out.fold(text, map, done);
        // Switches are rewritten once bodies are braced and before `continue` is given its step.
        if i == 0 {
            let (text, map, done) = run_rounds(&out.text, switch::find_switch_edits);
            out.fold(text, map, done);
        }
    }
    out
}

impl Rewritten {
    fn fold(&mut self, text: String, map: SpanMap, done: bool) {
        self.text = text;
        self.map.append(map);
        self.reached_fixed_point &= done;
    }
}

/// True when `node` sits inside a syntax error or holds one.
fn touches_error(node: &ast_grep_core::Node<'_, StrDoc<SupportLang>>) -> bool {
    node.ancestors().any(|a| a.is_error()) || node.dfs().any(|n| n.is_error() || n.is_missing())
}

/// A match found in one round: the replaced range, the inserted text and its copy segments.
struct PendingEdit {
    start: usize,
    end: usize,
    text: String,
    copies: Vec<CopySegment>,
}

/// Applies `rules` until none matches or the round limit is hit; the flag is true if none matched.
fn run_phase(src: &str, rules: &[CompiledRule]) -> (String, SpanMap, bool) {
    run_rounds(src, |text| find_edits(text, rules))
}

/// Applies the edits `find` returns until it returns none or the round limit is hit.
fn run_rounds(src: &str, find: impl Fn(&str) -> Vec<PendingEdit>) -> (String, SpanMap, bool) {
    let mut text = src.to_string();
    let mut map = SpanMap::identity();
    for _ in 0..MAX_ROUNDS {
        let mut edits = find(&text);
        if edits.is_empty() {
            return (text, map, true);
        }
        // Outermost first; an edit nested inside a kept one waits for the next round.
        edits.sort_by_key(|e| (e.start, std::cmp::Reverse(e.end)));
        let mut kept: Vec<PendingEdit> = Vec::new();
        let mut last_end = 0;
        for edit in edits {
            if edit.start >= last_end {
                last_end = edit.end;
                kept.push(edit);
            }
        }
        let (next, records) = apply(&text, kept);
        map.push_round(records);
        text = next;
    }
    (text, map, false)
}

fn find_edits(text: &str, rules: &[CompiledRule]) -> Vec<PendingEdit> {
    let root = SupportLang::C.ast_grep(text);
    let mut edits = Vec::new();
    for rule in rules {
        for found in root.root().find_all(&rule.config.matcher) {
            if touches_error(found.get_node()) {
                continue;
            }
            // Only the position and length of the replaced node are taken from ast-grep.
            let edit = found.make_edit(&rule.config.matcher, &rule.config.fixer[0]);
            let (inserted, copies) = expand(&rule.template, found.get_env(), text);
            edits.push(PendingEdit {
                start: edit.position,
                end: edit.position + edit.deleted_length,
                text: inserted,
                copies,
            });
        }
    }
    edits
}

/// Splices the sorted, disjoint `edits` into `text`, recording where each one landed.
fn apply(text: &str, edits: Vec<PendingEdit>) -> (String, Vec<EditRecord>) {
    let mut out = String::new();
    let mut cursor = 0;
    let mut records = Vec::new();
    for edit in edits {
        out.push_str(&text[cursor..edit.start]);
        let new_start = out.len();
        out.push_str(&edit.text);
        let copies = edit
            .copies
            .into_iter()
            .map(|c| CopySegment { new_start: new_start + c.new_start, new_end: new_start + c.new_end, ..c })
            .collect();
        records.push(EditRecord {
            old_start: edit.start,
            old_end: edit.end,
            new_start,
            new_end: out.len(),
            copies,
        });
        cursor = edit.end;
    }
    out.push_str(&text[cursor..]);
    (out, records)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::span::Span;
    use crate::testing::{golden_cases, unsupported_counts, CORPUS};
    use crate::translate::build_translation_unit;

    /// Every input the contract tests run over: the shared corpus and the golden cases.
    fn inputs() -> Vec<String> {
        CORPUS.iter().map(|s| s.to_string()).chain(golden_cases().into_iter().map(|(_, s)| s)).collect()
    }

    fn span_of(text: &str, needle: &str) -> Span {
        let start = text.find(needle).unwrap();
        Span::new(start, start + needle.len())
    }

    #[test]
    fn rewrite_source_with_nothing_to_rewrite_is_the_identity() {
        for src in ["", "int f(void) { return 1; }"] {
            let out = rewrite_source(src);
            assert_eq!(out.text, src);
            assert!(out.reached_fixed_point);
            assert_eq!(out.map.to_original(Span::new(0, src.len())), Span::new(0, src.len()));
        }
    }

    #[test]
    fn constructs_inside_a_broken_region_are_not_rewritten() {
        let src = "int f( { a += 1; for (";
        let out = rewrite_source(src);
        assert_eq!(out.text, src);
        assert_eq!(out.map.to_original(Span::new(5, 9)), Span::new(5, 9));
    }

    #[test]
    fn clean_code_next_to_a_syntax_error_is_still_rewritten() {
        let src = "int f(int n) { n += 1; return n; } int g( {";
        let out = rewrite_source(src);
        assert!(out.text.contains("n = n + (1);"), "{}", out.text);
        let original = out.map.to_original(span_of(&out.text, "n + (1)"));
        assert_eq!(original.slice(src), "n += 1");
    }

    #[test]
    fn copied_text_maps_back_exactly() {
        let src = "int f(int n) { for (int i = 0; i < n; i++) { g(i); } return 0; }";
        let out = rewrite_source(src);
        assert!(!out.text.contains("for ("), "{}", out.text);
        for needle in ["i < n", "g(i);", "int i = 0;"] {
            let original = out.map.to_original(span_of(&out.text, needle));
            assert_eq!(original.slice(src), needle);
        }
    }

    #[test]
    fn synthesized_text_maps_to_the_whole_construct() {
        let src = "int f(int n) { for (int i = 0; i < n; i++) { g(i); } return 0; }";
        let out = rewrite_source(src);
        let original = out.map.to_original(span_of(&out.text, "while ("));
        assert_eq!(original.slice(src), "for (int i = 0; i < n; i++) { g(i); }");
    }

    #[test]
    fn rewrite_source_is_idempotent() {
        for src in inputs() {
            let once = rewrite_source(&src).text;
            assert_eq!(rewrite_source(&once).text, once, "not idempotent on:\n{src}");
        }
    }

    #[test]
    fn rewrite_source_never_introduces_unsupported() {
        for src in inputs() {
            // Totals, not kinds: an index rewrite exposes the kind hidden inside an opaque `ArrayRef`.
            let before: usize = unsupported_counts(&build_translation_unit(&src)).values().sum();
            let after: usize = unsupported_counts(&build_translation_unit(&rewrite_source(&src).text)).values().sum();
            assert!(after <= before, "unsupported nodes grew from {before} to {after} on:\n{src}");
        }
    }

    #[test]
    fn every_input_reaches_a_fixed_point() {
        for src in inputs() {
            assert!(rewrite_source(&src).reached_fixed_point, "no fixed point on:\n{src}");
        }
    }

    #[test]
    fn the_four_value_increment_forms_are_hoisted() {
        for (src, expected) in [
            ("int f(int i, int j) { i = j++; return i; }", "i = j; j = j + 1;"),
            ("int f(int i, int j) { i = j--; return i; }", "i = j; j = j - 1;"),
            ("int f(int i, int j) { i = ++j; return i; }", "j = j + 1; i = j;"),
            ("int f(int i, int j) { i = --j; return i; }", "j = j - 1; i = j;"),
        ] {
            assert!(rewrite_source(src).text.contains(expected), "{src}");
        }
    }

    #[test]
    fn unsafe_increment_positions_are_left_alone() {
        for (src, expected) in [(
            "int f(int *p, int i) { i = p[0]++; return i; }",
            "int f(int *p, int i) { i = *((p) + (0))++; return i; }",
        )] {
            assert_eq!(rewrite_source(src).text, expected);
        }
    }

    #[test]
    fn an_increment_in_an_unbraced_body_is_hoisted_once_braced() {
        let out = rewrite_source("int f(int i, int j) { if (i) i = j++; return i; }").text;
        assert_eq!(out, "int f(int i, int j) { if (i) { i = j; j = j + 1; } return i; }");
    }

    #[test]
    fn a_nested_rewrite_maps_back_through_a_copied_operand() {
        let src = "int f(int a, int b) { a += (b += 1); return a; }";
        let out = rewrite_source(src);
        let inner = out.map.to_original(span_of(&out.text, "b = b + (1)"));
        assert_eq!(inner.slice(src), "b += 1");
        let outer = out.map.to_original(span_of(&out.text, "a = a +"));
        assert_eq!(outer.slice(src), "a += (b += 1)");
    }

    #[test]
    fn a_step_inserted_before_a_continue_maps_to_the_loop_header_step() {
        let src = "int f(int n) { for (int i = 0; i < n; i++) { if (i) continue; g(i); } return 0; }";
        let out = rewrite_source(src);
        let start = out.text.find("{ i = i + 1; /*csearch:step*/ continue; }").unwrap() + 2;
        let original = out.map.to_original(Span::new(start, start + 1));
        assert_eq!(original.slice(src), "i");
        assert_eq!(original.start, src.find("i++").unwrap());
    }

    #[test]
    fn the_copied_operand_anchors_the_new_increment_to_the_original_one() {
        let src = "int f(int i, int j) { i = j++; return i; }";
        let out = rewrite_source(src);
        let start = out.text.find("; j = j + 1;").unwrap() + 2;
        let original = out.map.to_original(Span::new(start, start + 1));
        // The new statement's `j` is a copy of the `j` in the original `j++`.
        assert_eq!(original.slice(src), "j");
        assert_eq!(original.start, src.find("j++").unwrap());
    }
}
