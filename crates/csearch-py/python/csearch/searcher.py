import os

from ._native import CodeBase, SaturationReport
from .patterns import compile_expr, compile_stmts
from .results import Match, StatementMatch, make_match, make_statement_match
from .rules import Rule, load_rules


class Searcher:
    """A C source loaded for pattern search, with rewrite rules and saturation."""

    def __init__(self, source: str, code_base: CodeBase):
        self._source = source
        self._code_base = code_base

    @classmethod
    def from_source(cls, source: str) -> "Searcher":
        """Loads C source text."""
        return cls(source, CodeBase.from_source(source))

    @classmethod
    def from_file(cls, path: "str | os.PathLike") -> "Searcher":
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
    def skipped(self) -> list:
        """The (name, error text) of every item left out of the search."""
        return self._code_base.skipped

    @property
    def rule_count(self) -> int:
        """The number of rules added so far."""
        return self._code_base.rule_count

    def add_rules(self, rules) -> None:
        """Adds rules given as a path, a `Rule`, a native dict, or an iterable of `Rule` and dict."""
        if isinstance(rules, (str, os.PathLike)):
            natives = load_rules(rules)
        else:
            items = [rules] if isinstance(rules, (Rule, dict)) else list(rules)
            natives = [item.to_native() if isinstance(item, Rule) else item for item in items]
        self._code_base.add_rules(natives)

    def saturate(self, node_limit: int = 100_000, iter_limit: int = 30, time_limit: float = 60.0) -> SaturationReport:
        """Applies the rules added so far until nothing new appears or a limit is reached."""
        return self._code_base.saturate(node_limit, iter_limit, time_limit)

    def search(self, pattern: str) -> list[Match]:
        """Finds every place a C expression pattern matches."""
        native = self._code_base.search_expr(compile_expr(pattern))
        return [make_match(self._source, m) for m in native]

    def search_stmts(self, pattern: str) -> list[StatementMatch]:
        """Finds every body whose statements match a C statement-list pattern."""
        tokens = compile_stmts(pattern)
        native = self._code_base.search_statements(tokens)
        return [make_statement_match(self._source, m, tokens) for m in native]
