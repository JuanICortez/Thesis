use std::path::PathBuf;
use std::process::{Command, Output};

const SOURCE: &str = "int f(int x) {\n    return x * 2;\n}\n";

fn rule_file(name: &str, json: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}.json"));
    std::fs::write(&path, json).unwrap();
    path
}

fn cli(rules: &PathBuf) -> Output {
    Command::new(env!("CARGO_BIN_EXE_csearch-cli"))
        .args(["-e", SOURCE, "--rules"])
        .arg(rules)
        .args(["--", "(add ?a ?b)"])
        .output()
        .unwrap()
}

#[test]
fn matching_through_a_rule_file_exits_zero() {
    let rules = rule_file(
        "good",
        r#"[{"name": "mul-two", "lhs": "(mul ?a 2)", "rhs": "(add ?a ?a)"}]"#,
    );
    let output = cli(&rules);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "1 match\n2 |     return x * 2;\n\n"
    );
}

#[test]
fn a_malformed_rule_file_exits_non_zero_naming_the_rule() {
    let rules = rule_file(
        "bad",
        r#"[{"name": "oops", "lhs": "(mul ?a 2)", "rhs": "(add ?a ?z)"}]"#,
    );
    let output = cli(&rules);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("oops"));
}
