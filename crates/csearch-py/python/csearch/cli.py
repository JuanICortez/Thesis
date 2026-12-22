import argparse
import re
import sys
from typing import Optional

from ._native import CSearchError
from .searcher import Searcher


def _non_negative(kind):
    """Returns an argparse type that parses with `kind` and rejects negative values."""

    def parse(text: str):
        value = kind(text)
        if not value >= 0:
            raise argparse.ArgumentTypeError(f"must not be negative, got {text}")
        return value

    return parse


def _parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(prog="csearch", description="Search C code with C-style patterns.")
    parser.add_argument("args", nargs="+", metavar="[FILE] PATTERN", help="a file and a pattern, or only a pattern with -e")
    parser.add_argument("-e", "--source", metavar="SRC", help="search this C text instead of a file")
    parser.add_argument("--stmts", action="store_true", help="treat PATTERN as a list of C statements")
    parser.add_argument("--rules", action="append", default=[], metavar="FILE", help="rule file to add; repeatable")
    parser.add_argument("--node-limit", type=_non_negative(int), default=100_000, metavar="N")
    parser.add_argument("--iter-limit", type=_non_negative(int), default=30, metavar="N")
    parser.add_argument("--time-limit", type=_non_negative(float), default=60.0, metavar="SECONDS")
    return parser


def _rows(src: str, spans) -> list:
    """Lists the 1-based number and text of every source line the spans touch, once each."""
    lines = re.findall(r"[^\n]*\n|[^\n]+", src) or [""]
    rows, offset = [], 0
    for number, line in enumerate(lines, start=1):
        line_end = offset + max(len(line), 1)
        if any(s.start < line_end and max(s.end, s.start + 1) > offset for s in spans):
            rows.append((number, line.rstrip("\n").rstrip("\r")))
        offset = line_end
    return rows


def _render(src: str, groups) -> str:
    """Formats the match groups as the Rust command line does."""
    groups = [g for g in groups if g]
    width = len(str(max(len(src.split("\n")) - src.endswith("\n"), 1)))
    out = f"{len(groups)} {'match' if len(groups) == 1 else 'matches'}\n"
    for spans in groups:
        out += "".join(f"{number:>{width}} | {text}\n" for number, text in _rows(src, spans))
        out += "\n"
    return out


def main(argv: Optional[list] = None) -> int:
    """Runs the command line and returns its exit code."""
    parser = _parser()
    options = parser.parse_args(argv)
    if len(options.args) != (1 if options.source is not None else 2):
        parser.error("give FILE and PATTERN, or only PATTERN with -e")
    pattern = options.args[-1]
    try:
        if options.source is not None:
            searcher = Searcher.from_source(options.source)
        else:
            searcher = Searcher.from_file(options.args[0])
        for name, error in searcher.skipped:
            print(f"skipped {name}: {error}", file=sys.stderr)
        if options.rules:
            for path in options.rules:
                searcher.add_rules(path)
            report = searcher.saturate(options.node_limit, options.iter_limit, options.time_limit)
            if report.stop_reason != "saturated":
                print(
                    f"warning: saturation stopped at {report.stop_reason} after {report.iterations} "
                    f"iterations ({report.nodes} nodes); matches may be missing",
                    file=sys.stderr,
                )
        if options.stmts:
            groups = [m.spans for m in searcher.search_stmts(pattern)]
        else:
            groups = [m.spans for m in searcher.search(pattern)]
    except (CSearchError, OSError, ValueError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 1
    sys.stdout.write(_render(searcher.source, groups))
    return 0
