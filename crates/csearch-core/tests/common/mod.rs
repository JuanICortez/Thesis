//! Fixtures shared by the golden and parity tests.
#![allow(dead_code)] // each test binary uses a different part
use std::collections::HashMap;

pub const EXPECTED: &str = include_str!("../golden/expected.txt");

const CASES: &str = include_str!("../golden/cases.txt");

const SAMPLES: &[(&str, &str)] = &[
    ("basic.c", include_str!("../../../../examples/c-samples/basic.c")),
    ("if-samples.c", include_str!("../../../../examples/c-samples/if-samples.c")),
    ("rules-demo.c", include_str!("../../../../examples/c-samples/rules-demo.c")),
];

/// Every `(name, source)`: the sections of `cases.txt` followed by the sample files.
pub fn cases() -> Vec<(String, String)> {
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


/// Splits `expected.txt` into `(name -> rendered dump)`, each dump including its trailing newline.
pub fn expected_sections() -> HashMap<String, String> {
    let mut out: HashMap<String, String> = HashMap::new();
    let mut current = String::new();
    for line in EXPECTED.lines() {
        if let Some(name) = line.strip_prefix("=== ") {
            current = name.to_string();
            out.insert(current.clone(), String::new());
        } else if let Some(section) = out.get_mut(&current) {
            section.push_str(line);
            section.push('\n');
        }
    }
    out
}
