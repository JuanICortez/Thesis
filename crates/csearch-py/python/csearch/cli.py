import argparse
import re
import sys
from collections.abc import Callable, Sequence
from typing import NamedTuple, Self

from ._native import CSearchError, SaturationReport
from .dsl.spec import Limits, SearchSpec, Source
from .patterns import ExprPattern, StatementPattern
from .results import Span


class Row(NamedTuple):
    """A source line shown in the output: its 1-based number and its text."""

    number: int
    text: str


def _non_negative[T: (int, float)](kind: Callable[[str], T]) -> Callable[[str], T]:
    """Returns an argparse type that parses with `kind` and rejects negative values."""

    def parse(text: str) -> T:
        value = kind(text)
        if not value >= 0:
            raise argparse.ArgumentTypeError(f"must not be negative, got {text}")
        return value

    return parse


def _parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(prog="csearch", description="Search C code with C-style patterns.")
    parser.add_argument("args", nargs="*", metavar="[FILE] PATTERN", help="a file and a pattern, or only a pattern with -e")
    parser.add_argument("--spec", metavar="FILE", help="run the search described by a YAML file; no other input is allowed")
    parser.add_argument("-e", "--source", metavar="SRC", help="search this C text instead of a file")
    parser.add_argument("--stmts", action="store_true", help="treat PATTERN as a list of C statements")
    parser.add_argument("--rules", action="append", default=[], metavar="FILE", help="rule file to add; repeatable")
    parser.add_argument("--node-limit", type=_non_negative(int), metavar="N")
    parser.add_argument("--iter-limit", type=_non_negative(int), metavar="N")
    parser.add_argument("--time-limit", type=_non_negative(float), metavar="SECONDS")
    return parser


class MatchPrinter:
    """Renders matches the way the Rust command line does: each touched source line, numbered."""

    def __init__(self, src: str) -> None:
        self._lines = re.findall(r"[^\n]*\n|[^\n]+", src) or [""]
        self._width = len(str(max(len(src.split("\n")) - src.endswith("\n"), 1)))

    def render(self, groups: Sequence[Sequence[Span]]) -> str:
        """Formats the non-empty span groups under a `N match(es)` header."""
        groups = [group for group in groups if group]
        out = f"{len(groups)} {'match' if len(groups) == 1 else 'matches'}\n"
        for spans in groups:
            rows = self._rows(spans)
            out += "".join(f"{row.number:>{self._width}} | {row.text}\n" for row in rows) + "\n"
        return out

    def _rows(self, spans: Sequence[Span]) -> list[Row]:
        """Lists every source line the spans touch, once each."""
        rows: list[Row] = []
        offset = 0
        for number, line in enumerate(self._lines, start=1):
            line_end = offset + max(len(line), 1)
            if any(s.start < line_end and max(s.end, s.start + 1) > offset for s in spans):
                rows.append(Row(number, line.rstrip("\n").rstrip("\r")))
            offset = line_end
        return rows


class Command:
    """One run of the command line: options in, a `SearchSpec` run, rendered matches and an exit code out."""

    def __init__(self, options: argparse.Namespace) -> None:
        self._options = options

    @classmethod
    def parse(cls) -> Self:
        """Reads and checks the options from `sys.argv`; a usage error exits with status 2."""
        parser = _parser()
        options = parser.parse_args()
        if options.spec is not None:
            others = [options.args, options.source, options.stmts, options.rules]
            limits = [options.node_limit, options.iter_limit, options.time_limit]
            if any(others) or any(limit is not None for limit in limits):
                parser.error("--spec cannot be combined with other inputs")
        elif len(options.args) != (1 if options.source is not None else 2):
            parser.error("give FILE and PATTERN, or only PATTERN with -e")
        return cls(options)

    def run(self) -> int:
        """Builds the spec, runs it and prints the result; returns the exit code."""
        try:
            outcome = self._spec().run()
        except (CSearchError, OSError, ValueError, OverflowError) as error:
            print(f"error: {error}", file=sys.stderr)
            return 1
        for skipped in outcome.searcher.skipped:
            print(f"skipped {skipped.name}: {skipped.kind} at line {skipped.line}", file=sys.stderr)
        self._warn(outcome.report)
        sys.stdout.write(MatchPrinter(outcome.searcher.source).render(outcome.groups))
        return 0

    def _spec(self) -> SearchSpec:
        """The spec in the YAML file, or the one the flags describe."""
        options = self._options
        if options.spec is not None:
            return SearchSpec.from_yaml(options.spec)
        source = Source.embedded(options.source) if options.source is not None else Source.file(options.args[0])
        pattern = (StatementPattern if options.stmts else ExprPattern)(options.args[-1])
        default = Limits()
        limits = Limits(
            node_limit=default.node_limit if options.node_limit is None else options.node_limit,
            iter_limit=default.iter_limit if options.iter_limit is None else options.iter_limit,
            time_limit=default.time_limit if options.time_limit is None else options.time_limit,
        )
        return SearchSpec(source, pattern, tuple(options.rules), limits, allow_skipped=True)

    @staticmethod
    def _warn(report: SaturationReport | None) -> None:
        """Prints the saturation warning to stderr when a limit stopped it."""
        if report is not None and report.stop_reason != "saturated":
            print(
                f"warning: saturation stopped at {report.stop_reason} after {report.iterations} "
                f"iterations ({report.nodes} nodes); matches may be missing",
                file=sys.stderr,
            )


def main() -> int:
    """Runs the command line and returns its exit code."""
    return Command.parse().run()
