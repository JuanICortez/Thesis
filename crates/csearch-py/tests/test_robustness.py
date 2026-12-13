import subprocess
import sys

import csearch

SAMPLE = "int f(int a, int b) {\n    return a + b;\n}\n"


def run_python(code):
    return subprocess.run([sys.executable, "-c", code], capture_output=True, text=True, timeout=120)


def test_deeply_nested_source_does_not_kill_the_interpreter():
    done = run_python(
        "import csearch\n"
        "cb = csearch.CodeBase.from_source('int f(int a){return a' + '+a' * 2000 + ';}')\n"
        "print(cb.lowered)\n"
    )
    assert done.returncode == 0, done.stderr[-300:]


def test_a_deeply_nested_fragment_does_not_kill_the_interpreter():
    done = run_python(
        "import csearch\n"
        "csearch.compile_expr_pattern('a' + '+a' * 2000)\n"
        "print('ok')\n"
    )
    assert done.returncode == 0, done.stderr[-300:]
