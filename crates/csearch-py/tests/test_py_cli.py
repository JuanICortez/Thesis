import json
import shutil
import sys
import subprocess
from pathlib import Path

import pytest

from csearch.cli import MatchPrinter, main
from csearch.results import Span

ROOT = Path(__file__).resolve().parents[3]
RUST_CLI = ROOT / "target" / "debug" / "csearch-cli"
SAMPLE = "int f(int a, int b) {\n    int c;\n    c = a + b;\n    return c;\n}\n"
MUL = "int f(int x) {\n    return x * 2;\n}\n"
UNICODE = "int f(int a) {\n    /* é */ return a + 2;\n}\n"
MUL_TWO = {"name": "mul-two", "lhs": "(mul ?a 2)", "rhs": "(add ?a ?a)"}


def call_main(*argv):
    """Runs `main` as if `argv` had been typed on the command line."""
    with pytest.MonkeyPatch.context() as patch:
        patch.setattr(sys, "argv", ["csearch", *argv])
        return main()


def run(capsys, *argv):
    code = call_main(*argv)
    captured = capsys.readouterr()
    return code, captured.out, captured.err


def test_an_expression_search_prints_the_matching_line(capsys):
    assert run(capsys, "-e", SAMPLE, "?a + ?b") == (0, "1 match\n3 |     c = a + b;\n\n", "")


def test_no_match_prints_zero_matches(capsys):
    assert run(capsys, "-e", SAMPLE, "?a - ?b")[:2] == (0, "0 matches\n")


def test_a_statement_search_prints_the_assignment_line(capsys):
    code, out, _ = run(capsys, "-e", SAMPLE, "--stmts", "?l = ?r; ...")
    assert code == 0 and "c = a + b;" in out


def test_a_file_is_searched_when_no_inline_source_is_given(capsys, tmp_path):
    path = tmp_path / "f.c"
    path.write_text(SAMPLE)
    assert run(capsys, str(path), "?a + ?b")[1] == "1 match\n3 |     c = a + b;\n\n"


def test_a_rule_file_makes_the_other_form_match(capsys, tmp_path):
    rules = tmp_path / "rules.json"
    rules.write_text(json.dumps([MUL_TWO]))
    code, out, _ = run(capsys, "-e", MUL, "--rules", str(rules), "?a + ?b")
    assert (code, out) == (0, "1 match\n2 |     return x * 2;\n\n")


def test_a_limit_stop_warns_on_stderr(capsys, tmp_path):
    rules = tmp_path / "rules.json"
    rules.write_text(json.dumps([MUL_TWO]))
    _, _, err = run(capsys, "-e", MUL, "--rules", str(rules), "--iter-limit", "0", "?a + ?b")
    assert "warning: saturation stopped at iteration_limit" in err


@pytest.mark.parametrize(
    "argv",
    [["-e", SAMPLE, "a +"], ["-e", SAMPLE, "--rules", "nope.json", "?a"], ["no-such-file.c", "?a"]],
)
def test_a_user_error_prints_one_line_and_returns_one(capsys, argv):
    code, out, err = run(capsys, *argv)
    assert code == 1 and out == "" and err.startswith("error: ") and "Traceback" not in err


def test_a_skipped_function_is_reported_on_stderr(capsys):
    code, out, err = run(capsys, "-e", "int g() { goto end; end: return 1; }", "?a + ?b")
    assert code == 0 and out == "0 matches\n"
    assert err.startswith("skipped g: ") and err.rstrip().endswith("at line 1")


@pytest.fixture(scope="session")
def rust_cli():
    if shutil.which("cargo") is None:
        pytest.skip("cargo is not installed, so the Rust CLI cannot be built")
    subprocess.run(["cargo", "build", "-q", "-p", "csearch-cli"], cwd=ROOT, check=True)
    return RUST_CLI


def rust_out(rust_cli, src, *tokens, flags=()):
    done = subprocess.run([rust_cli, "-e", src, *flags, "--", *tokens], capture_output=True, text=True, check=True)
    return done.stdout


@pytest.mark.parametrize(
    "src, c_pattern, tokens, flags",
    [
        (SAMPLE, "?a + ?b", ["(add ?a ?b)"], []),
        (SAMPLE, "_ + _", ["(add ?x ?y)"], []),
        (UNICODE, "?a + ?b", ["(add ?a ?b)"], []),
        (SAMPLE, "?l = ?r; ...", ["(assign ?l ?r)", "..."], ["--stmts"]),
        (SAMPLE, "?a - ?b", ["(sub ?a ?b)"], []),
    ],
)
def test_the_output_matches_the_rust_cli(capsys, rust_cli, src, c_pattern, tokens, flags):
    code, out, _ = run(capsys, "-e", src, *flags, c_pattern)
    assert code == 0 and out == rust_out(rust_cli, src, *tokens, flags=flags)


def test_a_rule_search_matches_the_rust_cli(capsys, rust_cli, tmp_path):
    rules = tmp_path / "rules.json"
    rules.write_text(json.dumps([MUL_TWO]))
    out = run(capsys, "-e", MUL, "--rules", str(rules), "?a + ?b")[1]
    assert out == rust_out(rust_cli, MUL, "(add ?a ?b)", flags=["--rules", str(rules)])


@pytest.mark.parametrize("flag", ["--node-limit", "--iter-limit", "--time-limit"])
def test_a_negative_limit_is_a_usage_error_not_a_traceback(capsys, flag):
    with pytest.raises(SystemExit) as stop:
        call_main("-e", SAMPLE, flag, "-1", "?a")
    assert stop.value.code == 2 and "Traceback" not in capsys.readouterr().err


def test_a_non_list_rule_file_is_one_error_line(capsys, tmp_path):
    rules = tmp_path / "rules.json"
    rules.write_text("{}")
    code, out, err = run(capsys, "-e", SAMPLE, "--rules", str(rules), "?a")
    assert code == 1 and err.startswith("error: ") and "Traceback" not in err


def test_a_match_printer_renders_the_lines_each_group_touches():
    src = "a\nb + c\nd\n"
    group = [Span.from_offsets(src, 2, 7)]
    assert MatchPrinter(src).render([group, []]) == "1 match\n2 | b + c\n\n"


def test_a_match_printer_pads_numbers_to_the_width_of_the_line_count():
    src = "\n" * 9 + "x\n"
    assert MatchPrinter(src).render([[Span.from_offsets(src, 0, 1)]]).splitlines()[1] == " 1 | "


JOB = Path(__file__).parent / "data" / "job.yml"


def test_a_spec_file_prints_the_same_as_the_equivalent_flags(capsys, tmp_path):
    rules = tmp_path / "rules.json"
    rules.write_text(json.dumps([MUL_TWO]))
    by_flags = run(capsys, "-e", MUL, "--rules", str(rules), "?a + ?b")
    assert by_flags[1] != "0 matches\n"
    assert run(capsys, "--spec", str(JOB)) == by_flags


@pytest.mark.parametrize(
    "extra",
    [["-e", MUL], ["--stmts"], ["?a + ?b"], ["--rules", "r.json"], ["--iter-limit", "3"], ["--node-limit", "3"], ["--time-limit", "3"]],
)
def test_a_spec_cannot_be_mixed_with_other_inputs(capsys, extra):
    with pytest.raises(SystemExit) as stop:
        call_main("--spec", str(JOB), *extra)
    assert stop.value.code == 2 and "--spec cannot be combined" in capsys.readouterr().err


def test_a_malformed_spec_prints_one_error_line_naming_the_part(capsys, tmp_path):
    spec = tmp_path / "job.yml"
    spec.write_text('source: {embedded: "x"}\npattern: {expression: "?a"}\nrule: []\n')
    code, out, err = run(capsys, "--spec", str(spec))
    assert code == 1 and out == "" and err.startswith("error: rule") and "Traceback" not in err


def test_a_missing_spec_file_is_an_error_line(capsys, tmp_path):
    code, _, err = run(capsys, "--spec", str(tmp_path / "nope.yml"))
    assert code == 1 and err.startswith("error: ") and "nope.yml" in err


def test_a_limit_stop_in_a_spec_warns_like_the_flags_do(capsys, tmp_path):
    spec = tmp_path / "job.yml"
    spec.write_text(JOB.read_text().replace("iter-limit: 30", "iter-limit: 0"))
    _, _, err = run(capsys, "--spec", str(spec))
    assert "warning: saturation stopped at iteration_limit" in err


def test_a_spec_with_a_statement_pattern_prints_the_matching_line(capsys, tmp_path):
    spec = tmp_path / "job.yml"
    spec.write_text('source: {embedded: "int f(int x) {\\n    return x;\\n}\\n"}\npattern: {statement: "return ?v;"}\n')
    assert run(capsys, "--spec", str(spec))[1] == "1 match\n2 |     return x;\n\n"


def test_a_limit_too_big_for_the_native_layer_is_one_error_line(capsys, tmp_path):
    rules = tmp_path / "rules.json"
    rules.write_text(json.dumps([MUL_TWO]))
    code, _, err = run(capsys, "-e", MUL, "--rules", str(rules), "--node-limit", "9" * 25, "?a + ?b")
    assert code == 1 and err.startswith("error: ") and "Traceback" not in err


SKIPPED_SPEC = (
    'source: {embedded: "int ok() { return 1; }\\nint g() { goto end; end: return 2; }\\n"}\n'
    'pattern: {statement: "... return ?x; ..."}\n'
)


def test_a_spec_with_a_skipped_function_exits_one_and_names_it(capsys, tmp_path):
    spec = tmp_path / "job.yml"
    spec.write_text(SKIPPED_SPEC)
    code, out, err = run(capsys, "--spec", str(spec))
    assert code == 1 and out == ""
    assert err.startswith("error: function g skipped: unsupported ") and "at line 2" in err


def test_allow_skipped_in_a_spec_keeps_exit_zero_and_prints_the_skip(capsys, tmp_path):
    spec = tmp_path / "job.yml"
    spec.write_text(SKIPPED_SPEC + "config: {allow-skipped: true}\n")
    code, out, err = run(capsys, "--spec", str(spec))
    assert code == 0 and out.startswith("1 match")
    assert err.startswith("skipped g: ") and err.rstrip().endswith("at line 2")
