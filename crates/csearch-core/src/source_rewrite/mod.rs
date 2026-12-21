//! Rewrites C text with built-in ast-grep rules before translation, keeping a map back to the original spans.

mod expand;
mod rules;
mod span_map;

use ast_grep_core::tree_sitter::LanguageExt;
use ast_grep_language::SupportLang;

use expand::expand;
use rules::CompiledRule;
pub use span_map::{CopySegment, EditRecord, SpanMap};

const MAX_ROUNDS: usize = 16;

/// The result of rewriting a source text.
pub struct Rewritten {
    pub text: String,
    pub map: SpanMap,
    /// False when a phase hit the round limit before running out of matches.
    pub reached_fixed_point: bool,
}

/// Rewrites `src` with every built-in rule, in phases, and returns the new text with its span map.
/// Source that does not parse cleanly is returned unchanged.
pub fn rewrite_source(src: &str) -> Rewritten {
    let mut out = Rewritten { text: src.to_string(), map: SpanMap::identity(), reached_fixed_point: true };
    if has_syntax_error(src) {
        return out;
    }
    for phase in rules::phases() {
        let (text, map, done) = run_phase(&out.text, phase);
        out.text = text;
        out.map.append(map);
        out.reached_fixed_point &= done;
    }
    out
}

fn has_syntax_error(src: &str) -> bool {
    SupportLang::C.ast_grep(src).root().dfs().any(|node| node.is_error() || node.is_missing())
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
    let mut text = src.to_string();
    let mut map = SpanMap::identity();
    for _ in 0..MAX_ROUNDS {
        let mut edits = find_edits(&text, rules);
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
    use crate::cast::dump;
    use crate::normalize::normalize;
    use crate::normalize::testing::unsupported_counts;
    use crate::span::Span;
    use crate::testing::{golden_cases, CORPUS};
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
    fn source_with_a_syntax_error_is_returned_unrewritten() {
        let src = "int f( { a += 1; for (";
        let out = rewrite_source(src);
        assert_eq!(out.text, src);
        assert_eq!(out.map.to_original(Span::new(5, 9)), Span::new(5, 9));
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

    fn unsupported_total(unit: &crate::cast::TranslationUnit) -> usize {
        unsupported_counts(unit).values().sum()
    }

    /// The rules may differ from the Rust passes only by modelling something the passes left
    /// `Unsupported` (value-position `++`/`--`); everywhere else the two must agree.
    #[test]
    fn rewrite_then_normalize_agrees_with_normalize_alone() {
        for src in inputs() {
            let rewritten = rewrite_source(&src);
            let with_rules = normalize(build_translation_unit(&rewritten.text));
            let without = normalize(build_translation_unit(&src));
            if unsupported_total(&with_rules) < unsupported_total(&without) {
                continue;
            }
            assert_eq!(dump(&with_rules), dump(&without), "differs on:\n{src}\n  -> {}", rewritten.text);
        }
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
            let before = unsupported_counts(&build_translation_unit(&src));
            let after = unsupported_counts(&build_translation_unit(&rewrite_source(&src).text));
            for (kind, count) in &after {
                assert!(count <= before.get(kind).unwrap_or(&0), "`{kind}` grew on:\n{src}");
            }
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
            ("int f(int i, int j) { i = j++; return i; }", "i = j; j++;"),
            ("int f(int i, int j) { i = j--; return i; }", "i = j; j--;"),
            ("int f(int i, int j) { i = ++j; return i; }", "j++; i = j;"),
            ("int f(int i, int j) { i = --j; return i; }", "j--; i = j;"),
        ] {
            assert!(rewrite_source(src).text.contains(expected), "{src}");
        }
    }

    #[test]
    fn unsafe_increment_positions_are_left_alone() {
        for src in [
            "int f(int i, int j) { if (i) i = j++; return i; }",
            "int f(int i, int j) { while (i) i = ++j; return i; }",
            "int f(int *p, int i) { i = p[0]++; return i; }",
            "int f(int i, int j) { for (; i; i = j++) { } return i; }",
            "int f(int i, int j) { j++; i = j + 1; return i; }",
        ] {
            assert_eq!(rewrite_source(src).text, src);
        }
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
        let start = out.text.find("{ i++; continue; }").unwrap() + 2;
        let original = out.map.to_original(Span::new(start, start + 3));
        assert_eq!(original.slice(src), "i++");
        assert_eq!(original.start, src.find("i++").unwrap());
    }

    #[test]
    fn the_copied_operand_anchors_the_new_increment_to_the_original_one() {
        let src = "int f(int i, int j) { i = j++; return i; }";
        let out = rewrite_source(src);
        let from = out.text.find("; ").unwrap();
        let start = from + out.text[from..].find("j++;").unwrap();
        let original = out.map.to_original(Span::new(start, start + 4));
        // `j` is copied, `++;` is synthesized and snaps to the end of the edit.
        assert_eq!(original.slice(src), "j++;");
    }
}
