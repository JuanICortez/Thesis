use std::collections::BTreeMap;

use csearch_core::codebase::CodeBase;
use csearch_core::normalize::normalize;
use csearch_core::span::Span;
use csearch_core::subset::lower_translation_unit;
use csearch_core::translate::build_translation_unit;

fn get_text<'a>(src: &'a str) -> Vec<&'a str> {
    if src.is_empty() {
        vec![""]
    } else {
        src.split_inclusive('\n').collect()
    }
}

/// Lists the 1-based number and text of every source line a span touches, in line order, once each.
pub fn lines_of<'a>(src: &'a str, spans: &[Span]) -> Vec<(usize, &'a str)> {
    let mut offset: usize = 0;
    let mut lines_to_content = BTreeMap::new();

    let lines = get_text(src);

    for (idx, line) in lines.into_iter().enumerate() {
        let line_end = offset + line.len().max(1);
        let touched = spans
            .iter()
            .any(|s| s.start < line_end && s.end.max(s.start + 1) > offset);

        if touched {
            lines_to_content.insert(idx + 1, line.trim_end_matches(['\n', '\r']));
        }

        offset = line_end;
    }

    lines_to_content.into_iter().collect()
}

/// Formats each row as `"{number} | {text}"`, with the number right-aligned to `width`.
pub fn render_rows(rows: &[(usize, &str)], width: usize) -> String {
    rows.iter()
        .map(|(number, text)| format!("{number:>width$} | {text}\n"))
        .collect()
}

/// What a search asks for: one expression pattern, or a list of statement tokens.
pub enum Query {
    Expr(String),
    Stmts(Vec<String>),
}

/// The text a search prints: matches for stdout, the load report for stderr.
pub struct Outcome {
    pub stdout: String,
    pub stderr: String,
}

/// Loads `src`, runs `query` against it, and renders the matching lines and the load report.
pub fn run(src: &str, query: &Query) -> Result<Outcome, String> {
    let unit = lower_translation_unit(&normalize(build_translation_unit(src)));
    let stderr: String = unit
        .skipped
        .iter()
        .map(|s| format!("skipped {:?}: {:?}\n", s.name, s.error))
        .collect();
    let code_base = CodeBase::load(unit);

    let span_groups: Vec<Vec<Span>> = match query {
        Query::Expr(pattern) => code_base
            .search_expr(pattern)
            .map_err(|e| format!("{e:?}"))?
            .into_iter()
            .map(|m| m.spans)
            .collect(),
        Query::Stmts(tokens) => {
            let tokens: Vec<&str> = tokens.iter().map(String::as_str).collect();
            code_base
                .search_statements(&tokens)
                .map_err(|e| format!("{e:?}"))?
                .into_iter()
                .map(|m| m.spans.into_iter().flatten().collect())
                .collect()
        }
    };

    let width = src.lines().count().max(1).to_string().len();
    let noun = if span_groups.len() == 1 { "match" } else { "matches" };
    let mut stdout = format!("{} {noun}\n", span_groups.len());
    for spans in &span_groups {
        stdout.push_str(&render_rows(&lines_of(src, spans), width));
    }
    Ok(Outcome { stdout, stderr })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str =
        "int f(int a, int b) {\n    int c;\n    c = a + b;\n    return c;\n}\n";

    fn expr(pattern: &str) -> Query {
        Query::Expr(pattern.to_string())
    }

    #[test]
    fn an_expression_match_prints_its_line() {
        let out = run(SAMPLE, &expr("(add ?a ?b)")).unwrap();
        assert_eq!(out.stdout, "1 match\n3 |     c = a + b;\n");
    }

    #[test]
    fn no_match_prints_zero_matches() {
        assert_eq!(run(SAMPLE, &expr("(sub ?a ?b)")).unwrap().stdout, "0 matches\n");
    }

    #[test]
    fn a_statement_pattern_prints_each_token_line() {
        let tokens = ["...", "(assign ?l ?r)", "..."].map(String::from).to_vec();
        let out = run(SAMPLE, &Query::Stmts(tokens)).unwrap();
        assert!(out.stdout.contains("c = a + b;"), "{}", out.stdout);
    }

    #[test]
    fn a_statement_match_prints_the_lines_of_every_token() {
        let src = "void f(int a, int c, int d) {\n    c = a;\n    d = c + 1;\n}\n";
        let tokens = ["(assign ?l ?r)", "(assign ?m (add ?x ?y))"]
            .map(String::from)
            .to_vec();
        let out = run(src, &Query::Stmts(tokens)).unwrap();
        assert_eq!(out.stdout, "1 match\n2 |     c = a;\n3 |     d = c + 1;\n");
    }

    #[test]
    fn a_malformed_pattern_is_an_error_not_a_panic() {
        assert!(run(SAMPLE, &expr("(add ?a")).is_err());
    }

    #[test]
    fn an_unlowerable_item_is_reported_on_stderr_and_the_rest_still_searches() {
        let src = "int g;\nint f(int a, int b) { return a + b; }\n";
        let out = run(src, &expr("(add ?a ?b)")).unwrap();
        assert!(!out.stderr.is_empty());
        assert!(out.stdout.starts_with("1 match"), "{}", out.stdout);
    }

    fn span_of(src: &str, needle: &str) -> Span {
        let start = src.find(needle).unwrap();
        Span::new(start, start + needle.len())
    }

    #[test]
    fn a_span_inside_one_line_gives_that_line() {
        let src = "a\nb + c\nd";
        assert_eq!(lines_of(src, &[span_of(src, "b + c")]), [(2, "b + c")]);
    }

    #[test]
    fn a_multi_line_span_gives_every_line_it_covers() {
        let src = "a\nb\nc\nd";
        let span = Span::new(src.find('a').unwrap(), src.find('c').unwrap() + 1);
        assert_eq!(lines_of(src, &[span]), [(1, "a"), (2, "b"), (3, "c")]);
    }

    #[test]
    fn overlapping_spans_give_each_line_once() {
        let src = "x = a + b;\n";
        let spans = [span_of(src, "a + b"), span_of(src, "x = a")];
        assert_eq!(lines_of(src, &spans), [(1, "x = a + b;")]);
    }

    #[test]
    fn rows_come_out_in_line_order_whatever_the_span_order() {
        let src = "a\nb\nc";
        let spans = [span_of(src, "c"), span_of(src, "a")];
        assert_eq!(lines_of(src, &spans), [(1, "a"), (3, "c")]);
    }

    #[test]
    fn the_last_line_without_a_newline_is_found() {
        let src = "a\nb";
        assert_eq!(lines_of(src, &[span_of(src, "b")]), [(2, "b")]);
    }

    #[test]
    fn crlf_is_not_part_of_the_text() {
        let src = "a\r\nb\r\n";
        assert_eq!(lines_of(src, &[span_of(src, "a")]), [(1, "a")]);
    }

    #[test]
    fn no_spans_give_no_rows() {
        assert!(lines_of("a\nb", &[]).is_empty());
    }

    #[test]
    fn an_empty_span_in_an_empty_source_gives_the_empty_first_line() {
        assert_eq!(lines_of("", &[Span::new(0, 0)]), [(1, "")]);
    }

    #[test]
    fn render_rows_pads_the_number_to_the_width() {
        assert_eq!(render_rows(&[(3, "x")], 3), "  3 | x\n");
    }
}
