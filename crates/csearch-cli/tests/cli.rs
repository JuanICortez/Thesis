use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

const SAMPLE: &str = "int f(int a, int b) {\n    int c;\n    c = a + b;\n    return c;\n}\n";

fn cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_csearch-cli"))
        .args(args)
        .output()
        .unwrap()
}

fn sample_file(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".tmp");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    fs::write(&path, SAMPLE).unwrap();
    path
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn a_file_and_a_pattern_print_the_matching_line() {
    let path = sample_file("file_and_pattern.c");
    let out = cli(&[path.to_str().unwrap(), "(add ?a ?b)"]);
    assert!(out.status.success());
    assert_eq!(stdout(&out), "1 match\n3 |     c = a + b;\n\n");
}

#[test]
fn dash_e_takes_the_source_inline() {
    let out = cli(&["-e", "int f(int a,int b){return a+b;}", "(add ?a ?b)"]);
    assert!(out.status.success());
    assert!(stdout(&out).starts_with("1 match"), "{}", stdout(&out));
}

#[test]
fn stmts_mode_takes_tokens_after_the_source() {
    let path = sample_file("stmts_mode.c");
    let out = cli(&[path.to_str().unwrap(), "--stmts", "...", "(assign ?l ?r)", "..."]);
    assert!(out.status.success());
    assert!(stdout(&out).contains("c = a + b;"), "{}", stdout(&out));
}

#[test]
fn zero_matches_still_exits_zero() {
    let path = sample_file("zero_matches.c");
    let out = cli(&[path.to_str().unwrap(), "(sub ?a ?b)"]);
    assert!(out.status.success());
    assert_eq!(stdout(&out), "0 matches\n");
}

#[test]
fn a_malformed_pattern_exits_non_zero_with_a_message() {
    let out = cli(&["-e", "int f(void){}", "(add ?a"]);
    assert!(!out.status.success());
    assert!(!out.stderr.is_empty());
}

#[test]
fn no_source_at_all_is_a_usage_error() {
    assert!(!cli(&[]).status.success());
}

#[test]
fn a_missing_file_exits_non_zero() {
    assert!(!cli(&["does_not_exist.c", "(add ?a ?b)"]).status.success());
}

#[test]
fn stmts_with_no_tokens_is_a_usage_error() {
    assert!(!cli(&["-e", "int f(void){}", "--stmts"]).status.success());
}

#[test]
fn dash_e_together_with_a_file_is_a_usage_error() {
    let path = sample_file("both.c");
    let out = cli(&["-e", "int f(void){}", path.to_str().unwrap(), "(add ?a ?b)"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("both"));
}

#[test]
fn stmts_with_a_file_but_no_tokens_is_a_usage_error() {
    let path = sample_file("no_tokens.c");
    let out = cli(&[path.to_str().unwrap(), "--stmts"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("--stmts"));
}

const SUM_AND_TWO: &str = "void f(int c, int d) {\n    c = 1 + 1;\n    d = 2;\n}\n";

#[test]
fn a_constant_sum_is_found_by_its_value() {
    let out = cli(&["-e", SUM_AND_TWO, "2"]);
    assert!(out.status.success());
    assert_eq!(stdout(&out), "1 match\n2 |     c = 1 + 1;\n3 |     d = 2;\n\n");
    let out = cli(&["-e", SUM_AND_TWO, "(add ?a ?b)"]);
    assert!(!stdout(&out).contains("1 + 1"));
}

#[test]
fn a_match_in_a_rewritten_loop_prints_the_original_line() {
    let src = "int f(int n) {\n    g(n);\n    for (int i = 0; i < n; i++) {\n        g(i);\n    }\n    return 0;\n}\n";
    let out = cli(&["-e", src, "(lt ?a ?b)"]);
    assert!(out.status.success());
    assert!(stdout(&out).contains("3 |     for (int i = 0; i < n; i++) {"), "{}", stdout(&out));
}
