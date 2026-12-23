from __future__ import annotations

from abc import ABC, abstractmethod
from dataclasses import dataclass
from pathlib import Path

from csearch._native import SaturationReport
from csearch.patterns import ExprPattern, StatementPattern
from csearch.results import Span
from csearch.rules import Rule
from csearch.searcher import Searcher

from .errors import SkippedError, SpecError

LIMIT_MAX = 2**63 - 1


def _check_limit(key: str, value: object, kind: type[int | float]) -> None:
    """Raises `SpecError` unless `value` is a non-negative number of `kind` (a bool never is)."""
    numbers = (int, float) if kind is float else (int,)
    if (
        isinstance(value, bool)
        or not isinstance(value, numbers)
        or not 0 <= value <= LIMIT_MAX
    ):
        raise SpecError(
            f"config.{key}: must be a non-negative number no larger than {LIMIT_MAX}"
        )


@dataclass(frozen=True)
class Limits:
    """The saturation limits of a run."""

    node_limit: int = 100_000
    iter_limit: int = 30
    time_limit: float = 60.0

    def __post_init__(self) -> None:
        _check_limit("node-limit", self.node_limit, int)
        _check_limit("iter-limit", self.iter_limit, int)
        _check_limit("time-limit", self.time_limit, float)
        object.__setattr__(self, "time_limit", float(self.time_limit))


class Source(ABC):
    """Where the C code comes from: a file or text given inline."""

    @staticmethod
    def file(path: str | Path) -> FileSource:
        """A source read from the UTF-8 file at `path`."""
        return FileSource(Path(path))

    @staticmethod
    def embedded(text: str) -> EmbeddedSource:
        """A source given as text."""
        return EmbeddedSource(text)

    @abstractmethod
    def load(self) -> Searcher:
        """Loads the source into a `Searcher`."""


@dataclass(frozen=True)
class FileSource(Source):
    """C code in a UTF-8 file."""

    path: Path

    def load(self) -> Searcher:
        """Loads the file into a `Searcher`."""
        return Searcher.from_file(self.path)


@dataclass(frozen=True)
class EmbeddedSource(Source):
    """C code given as text."""

    text: str

    def load(self) -> Searcher:
        """Loads the text into a `Searcher`."""
        return Searcher.from_source(self.text)


@dataclass(frozen=True)
class Outcome:
    """What a run produced: the loaded searcher, the span group of each match, the saturation report."""

    searcher: Searcher
    groups: list[list[Span]]
    report: SaturationReport | None


@dataclass(frozen=True)
class SearchSpec:
    """Everything one run needs: the source, the pattern, the rules and the saturation limits."""

    source: Source
    pattern: ExprPattern | StatementPattern
    rules: tuple[Rule | str, ...] = ()
    limits: Limits = Limits()
    allow_skipped: bool = False

    def run(self) -> Outcome:
        """Loads the source, adds the rules, saturates if there are any, and searches."""
        searcher = self.source.load()
        self._check_skipped(searcher)
        report = self._saturate(searcher)

        if isinstance(self.pattern, StatementPattern):
            groups = [match.spans for match in searcher.search_stmts(self.pattern)]
        else:
            groups = [match.spans for match in searcher.search(self.pattern)]

        return Outcome(searcher, groups, report)

    @classmethod
    def from_yaml(cls, path: str | Path) -> SearchSpec:
        """Reads a spec from the YAML file at `path`."""
        from .reader import read_spec

        return read_spec(path)

    def _check_skipped(self, searcher: Searcher) -> None:
        """Raises `SkippedError` listing every skipped item unless skips are allowed; preprocessor lines never count."""
        blocking = [s for s in searcher.skipped if not s.kind.startswith("preproc_")]

        if blocking and not self.allow_skipped:
            source = searcher.source.splitlines()
            lines = [
                f"function {s.name} skipped: unsupported {s.kind} at line {s.line}"
                if s.name
                else f"item skipped: unsupported {s.kind} at line {s.line}: `{source[s.line - 1].strip()}`"
                for s in blocking
            ]
            lines.append("set `config: allow-skipped: true` to search the rest of the source")
            raise SkippedError("\n".join(lines))

    def _saturate(self, searcher: Searcher) -> SaturationReport | None:
        report: SaturationReport | None = None

        if self.rules:
            for rule in self.rules:
                searcher.add_rules(rule)

            report = searcher.saturate(
                self.limits.node_limit, self.limits.iter_limit, self.limits.time_limit
            )

        return report
