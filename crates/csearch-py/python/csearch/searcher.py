from __future__ import annotations

from collections.abc import Iterable, Mapping
from functools import singledispatch
from pathlib import Path
from typing import Any, cast

from ._native import CodeBase, PatternError, SaturationReport
from .patterns import ExprPattern, Pattern, StatementPattern
from .results import Match, StatementMatch
from .rules import Rule, load_rules
from .types import NativeRule, Skipped

type RulesInput = str | Path | Rule | NativeRule | Iterable[Rule | NativeRule]
"""What `Searcher.add_rules` takes: a rule file, one rule, or several rules."""


@singledispatch
def process_rules(rules: RulesInput) -> list[NativeRule]:
    raise NotImplementedError(f"Cannot process rules of type: {type(rules)}")


@process_rules.register
def _process_path_rules(rules: str | Path) -> list[NativeRule]:
    return load_rules(rules)


@process_rules.register
def _(rules: Rule) -> list[NativeRule]:
    return [rules.to_native()]


@process_rules.register(Mapping)
def _process_mapping_rules(rules: Mapping[str, Any]) -> list[NativeRule]:
    return [cast(NativeRule, rules)]


@process_rules.register(Iterable)
def _process_iterable_rules(rules: Iterable[Rule | NativeRule]) -> list[NativeRule]:
    return [item.to_native() if isinstance(item, Rule) else item for item in rules]


class Searcher:
    """A C source loaded for pattern search, with rewrite rules and saturation."""

    def __init__(self, source: str, code_base: CodeBase) -> None:
        self._source = source
        self._code_base = code_base

    @classmethod
    def from_source(cls, source: str) -> Searcher:
        """Loads C source text."""
        return cls(source, CodeBase.from_source(source))

    @classmethod
    def from_file(cls, path: str | Path) -> Searcher:
        """Loads the UTF-8 C file at `path`."""
        with open(path, encoding="utf-8", newline="") as file:
            return cls.from_source(file.read())

    @property
    def source(self) -> str:
        """The loaded source text."""
        return self._source

    @property
    def lowered(self) -> int:
        """The number of functions that lowered."""
        return self._code_base.lowered

    @property
    def seen(self) -> int:
        """The number of function definitions seen."""
        return self._code_base.seen

    @property
    def skipped(self) -> list[Skipped]:
        """Every item left out of the search: its name, the unsupported construct and the line."""
        encoded = self.source.encode()
        return [
            Skipped(name, kind, encoded.count(b"\n", 0, start) + 1)
            for name, kind, start in self._code_base.skipped
        ]

    @property
    def rule_count(self) -> int:
        """The number of rules added so far."""
        return self._code_base.rule_count

    def add_rules(self, rules: RulesInput) -> None:
        """Adds rules given as a path, a `Rule`, a native dict, or an iterable of `Rule` and dict."""
        self._code_base.add_rules(process_rules(rules))

    def saturate(
        self, node_limit: int = 100_000, iter_limit: int = 30, time_limit: float = 60.0
    ) -> SaturationReport:
        """Applies the rules added so far until nothing new appears or a limit is reached."""
        return self._code_base.saturate(node_limit, iter_limit, time_limit)

    def search(self, pattern: str | ExprPattern) -> list[Match]:
        """Finds every place a C expression pattern matches."""
        native = self._code_base.search_expr(
            self._pattern(pattern, ExprPattern).compile()
        )

        return [Match.from_native(self._source, m) for m in native]

    def search_stmts(self, pattern: str | StatementPattern) -> list[StatementMatch]:
        """Finds every body whose statements match a C statement-list pattern."""
        tokens = self._pattern(pattern, StatementPattern).compile()
        native = self._code_base.search_statements(tokens)

        return [StatementMatch.from_native(self._source, m, tokens) for m in native]

    @staticmethod
    def _pattern[P: Pattern[Any]](pattern: str | P, kind: type[P]) -> P:
        """Returns `pattern` as an object of class `kind`, compiling text as that kind."""

        if isinstance(pattern, str):
            return kind(pattern)

        if not isinstance(pattern, kind):
            raise PatternError(
                f"wrong pattern kind: expected a pattern of kind {kind.noun}"
            )

        return pattern
