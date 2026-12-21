//! Snapshot of the prepared CAst for a fixed set of C sources, so a change to the
//! front half of the pipeline shows up as a readable diff.
//!
//! Regenerate with `UPDATE_GOLDEN=1 cargo test -p csearch-core --test golden`.
use csearch_core::cast::dump;
use csearch_core::pipeline::prepare;

const CASES: &str = include_str!("golden/cases.txt");
const EXPECTED: &str = include_str!("golden/expected.txt");

const SAMPLES: &[(&str, &str)] = &[
    ("basic.c", include_str!("../../../examples/c-samples/basic.c")),
    ("if-samples.c", include_str!("../../../examples/c-samples/if-samples.c")),
    ("rules-demo.c", include_str!("../../../examples/c-samples/rules-demo.c")),
];

/// Every `(name, source)`: the sections of `cases.txt` followed by the sample files.
fn cases() -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in CASES.lines() {
        if let Some(name) = line.strip_prefix("//// ") {
            out.push((name.to_string(), String::new()));
        } else if let Some((_, source)) = out.last_mut() {
            source.push_str(line);
            source.push('\n');
        }
    }
    out.extend(SAMPLES.iter().map(|(name, src)| (name.to_string(), src.to_string())));
    out
}

/// Renders each case as a `=== name` header followed by the dump of its prepared unit.
fn render(cases: &[(String, String)]) -> String {
    cases.iter().map(|(name, src)| format!("=== {name}\n{}\n", dump(&prepare(src)))).collect()
}

#[test]
fn golden_dumps_are_unchanged() {
    let rendered = render(&cases());
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/expected.txt");
        std::fs::write(path, &rendered).unwrap();
        return;
    }
    assert!(rendered == EXPECTED, "golden dumps changed; rerun with UPDATE_GOLDEN=1 and read the diff");
}

#[test]
fn every_case_has_a_section() {
    let headers = EXPECTED.lines().filter(|l| l.starts_with("=== ")).count();
    assert_eq!(headers, cases().len());
    assert!(cases().len() >= 60);
}
