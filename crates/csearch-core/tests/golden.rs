//! Snapshot of the prepared CAst for a fixed set of C sources, so a change to the
//! front half of the pipeline shows up as a readable diff.
//!
//! Regenerate with `UPDATE_GOLDEN=1 cargo test -p csearch-core --test golden`.
use csearch_core::cast::dump;
use csearch_core::pipeline::prepare;

mod common;
use common::{cases, EXPECTED};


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
