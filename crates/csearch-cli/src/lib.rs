use std::collections::BTreeMap;
use std::path::PathBuf;

use csearch_core::analysis::CAnalysis;
use csearch_core::codebase::{CodeBase, SaturationLimits, StopReason};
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

/// Rule files, saturation limits and analysis settings for a search; no rule files means no saturation.
#[derive(Default)]
pub struct Options {
    pub rule_files: Vec<PathBuf>,
    pub limits: SaturationLimits,
    pub materialize_constants: bool,
    pub dump_egraph: Option<PathBuf>,
}

/// The text a search prints: matches for stdout, the load report for stderr.
pub struct Outcome {
    pub stdout: String,
    pub stderr: String,
}

/// Loads `src`, runs `query` against it, and renders the matching lines and the load report.
pub fn run(src: &str, query: &Query, options: &Options) -> Result<Outcome, String> {
    let unit = lower_translation_unit(&normalize(build_translation_unit(src)));
    let mut stderr: String = unit
        .skipped
        .iter()
        .map(|s| format!("skipped {:?}: {:?}\n", s.name, s.error))
        .collect();
    let analysis = CAnalysis { materialize_constants: options.materialize_constants };
    let mut code_base = CodeBase::load_with(unit, analysis);

    if !options.rule_files.is_empty() {
        for file in &options.rule_files {
            code_base.add_rules_file(file).map_err(|e| e.to_string())?;
        }
        let report = code_base.saturate(&options.limits).map_err(|e| e.to_string())?;
        if !matches!(report.stop_reason, StopReason::Saturated) {
            stderr.push_str(&format!(
                "warning: saturation stopped at {:?} after {} iterations ({} nodes); matches may be missing\n",
                report.stop_reason, report.iterations, report.egraph_nodes
            ));
        }
    }

    // Reflects the e-graph after saturation.
    if let Some(path) = &options.dump_egraph {
        std::fs::write(path, code_base.dump_egraph())
            .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    }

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

    // A match with no written code has no line to show.
    let span_groups: Vec<Vec<Span>> = span_groups.into_iter().filter(|spans| !spans.is_empty()).collect();

    let width = src.lines().count().max(1).to_string().len();
    let noun = if span_groups.len() == 1 { "match" } else { "matches" };
    let mut stdout = format!("{} {noun}\n", span_groups.len());
    for spans in &span_groups {
        stdout.push_str(&render_rows(&lines_of(src, spans), width));
        stdout.push('\n');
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
        let out = run(SAMPLE, &expr("(add ?a ?b)"), &Options::default()).unwrap();
        assert_eq!(out.stdout, "1 match\n3 |     c = a + b;\n\n");
    }

    #[test]
    fn no_match_prints_zero_matches() {
        assert_eq!(run(SAMPLE, &expr("(sub ?a ?b)"), &Options::default()).unwrap().stdout, "0 matches\n");
    }

    #[test]
    fn a_statement_pattern_prints_each_token_line() {
        let tokens = ["...", "(assign ?l ?r)", "..."].map(String::from).to_vec();
        let out = run(SAMPLE, &Query::Stmts(tokens), &Options::default()).unwrap();
        assert!(out.stdout.contains("c = a + b;"), "{}", out.stdout);
    }

    #[test]
    fn a_statement_match_prints_the_lines_of_every_token() {
        let src = "void f(int a, int c, int d) {\n    c = a;\n    d = c + 1;\n}\n";
        let tokens = ["(assign ?l ?r)", "(assign ?m (add ?x ?y))"]
            .map(String::from)
            .to_vec();
        let out = run(src, &Query::Stmts(tokens), &Options::default()).unwrap();
        assert_eq!(out.stdout, "1 match\n2 |     c = a;\n3 |     d = c + 1;\n\n");
    }

    #[test]
    fn a_malformed_pattern_is_an_error_not_a_panic() {
        assert!(run(SAMPLE, &expr("(add ?a"), &Options::default()).is_err());
    }

    #[test]
    fn an_unlowerable_item_is_reported_on_stderr_and_the_rest_still_searches() {
        let src = "int g;\nint f(int a, int b) { return a + b; }\n";
        let out = run(src, &expr("(add ?a ?b)"), &Options::default()).unwrap();
        assert!(!out.stderr.is_empty());
        assert!(out.stdout.starts_with("1 match"), "{}", out.stdout);
    }

    const DOUBLE: &str = "int f(int x) {\n    return x * 2;\n}\n";
    const MUL_TWO: &str =
        r#"[{"name": "mul-two", "lhs": "(mul ?a 2)", "rhs": "(add ?a ?a)"}]"#;

    fn with_rules(name: &str, json: &str) -> Options {
        std::fs::create_dir_all(".tmp").unwrap();
        let path = PathBuf::from(format!(".tmp/cli-{name}.json"));
        std::fs::write(&path, json).unwrap();
        Options { rule_files: vec![path], ..Options::default() }
    }

    #[test]
    fn a_rule_makes_the_other_form_match() {
        let options = with_rules("mul-two", MUL_TWO);
        let out = run(DOUBLE, &expr("(add ?a ?b)"), &options).unwrap();
        assert_eq!(out.stdout, "1 match\n2 |     return x * 2;\n\n");
    }

    #[test]
    fn without_rules_the_other_form_does_not_match() {
        let out = run(DOUBLE, &expr("(add ?a ?b)"), &Options::default()).unwrap();
        assert_eq!(out.stdout, "0 matches\n");
    }

    #[test]
    fn a_malformed_rule_is_an_error_naming_the_rule() {
        let json = r#"[{"name": "oops", "lhs": "(mul ?a 2)", "rhs": "(add ?a ?z)"}]"#;
        let error = run(DOUBLE, &expr("(add ?a ?b)"), &with_rules("oops", json)).err().unwrap();
        assert!(error.contains("oops"), "{error}");
    }

    #[test]
    fn a_match_made_only_by_a_rule_has_no_line_and_is_not_counted() {
        let json = r#"[{"name": "m", "lhs": "(mul ?a 2)", "rhs": "(add (add ?a 0) ?a)"}]"#;
        let out = run(DOUBLE, &expr("(add ?p 0)"), &with_rules("spanless", json)).unwrap();
        assert_eq!(out.stdout, "0 matches\n");
    }

    #[test]
    fn a_limit_stop_warns_on_stderr_and_still_prints_matches() {
        let json = r#"[{"name": "grow", "lhs": "(add ?a ?b)", "rhs": "(add ?a (add ?b 0))"}]"#;
        let mut options = with_rules("grow", json);
        options.limits.node_limit = 100;
        options.limits.iter_limit = 10_000;
        let out = run(SAMPLE, &expr("(add ?a ?b)"), &options).unwrap();
        assert!(out.stderr.contains("warning: saturation stopped"), "{}", out.stderr);
        assert!(!out.stdout.starts_with("0 matches"), "{}", out.stdout);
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

    const SUM_AND_TWO: &str = "void f(int c, int d) {\n    c = 1 + 1;\n    d = 2;\n}\n";

    #[test]
    fn a_sum_and_its_value_print_separately_by_default() {
        let out = run(SUM_AND_TWO, &expr("(add ?a ?b)"), &Options::default()).unwrap();
        assert_eq!(out.stdout, "1 match\n2 |     c = 1 + 1;\n\n");
    }

    #[test]
    fn materializing_constants_prints_the_value_with_the_sum() {
        let options = Options { materialize_constants: true, ..Options::default() };
        let out = run(SUM_AND_TWO, &expr("(add ?a ?b)"), &options).unwrap();
        assert_eq!(out.stdout, "1 match\n2 |     c = 1 + 1;\n3 |     d = 2;\n\n");
    }
}
