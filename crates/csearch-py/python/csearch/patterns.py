import itertools
import re
from abc import ABC, abstractmethod
from functools import cached_property
from typing import ClassVar

from ._native import (
    CompiledPattern,
    PatternError,
    compile_expr_pattern,
    compile_stmts_pattern,
)
from .types import Tokens

PREFIX = "__csearch_"
WILDCARD = PREFIX + "w"
ELLIPSIS = PREFIX + "ellipsis"

_NAME = "[A-Za-z_][A-Za-z0-9_]*"
_TOKEN = re.compile(
    rf"""
    (?P<literal>"(?:[^"\\]|\\.)*"|'(?:[^'\\]|\\.)*')
  | (?P<unterminated>["'])
  | (?P<ellipsis>\.\.\.)
  | \?(?P<variable>{_NAME})
  | (?P<word>{_NAME})
    """,
    re.VERBOSE | re.DOTALL,
)


class _Rewriter:
    """Rewrites the `_`, `?name` and `...` of one pattern into plain C, numbering its wildcards."""

    def __init__(self, allow_ellipsis: bool) -> None:
        self._allow_ellipsis = allow_ellipsis
        self._wildcards = itertools.count()

    def rewrite(self, text: str) -> str:
        """Returns `text` as plain C that the Rust compiler accepts."""
        if PREFIX in text:
            raise PatternError(f"A pattern may not contain the reserved prefix {PREFIX!r}")
        if not text.strip():
            raise PatternError("The pattern is empty")
        return _TOKEN.sub(self._replace, text)

    def _replace(self, match: re.Match[str]) -> str:
        kind = match.lastgroup

        if kind == "unterminated":
            raise PatternError(f"Missing closing quote ({match.group()})")

        if kind == "ellipsis":
            if not self._allow_ellipsis:
                raise PatternError("`...` is only allowed in a statement pattern")
            return ELLIPSIS + "();"

        if kind == "word" and match.group() == "_":
            return f"{WILDCARD}{next(self._wildcards)}"

        return match["variable"] if kind == "variable" else match.group()


class Pattern[Compiled](ABC):
    """A C fragment with `_`, `?name` and (in statement patterns) `...` holes; compiles to a `Compiled`."""

    allows_ellipsis: ClassVar[bool]
    noun: ClassVar[str]

    def __init__(self, text: str, *, wildcards: bool = True) -> None:
        self.text = text
        self.wildcards = wildcards

    @cached_property
    def rewritten(self) -> str:
        """The pattern as plain C, holes replaced by reserved identifiers."""
        rewritten = _Rewriter(self.allows_ellipsis).rewrite(self.text)

        if not self.wildcards and WILDCARD in rewritten:
            raise PatternError("`_` is not allowed here; name the variable with `?name`")

        return rewritten

    @abstractmethod
    def compile(self) -> Compiled:
        """Compiles the pattern to what the matching native search takes."""

    @staticmethod
    def _restore(compiled: CompiledPattern) -> Tokens:
        """Turns the slots and the ellipsis marker in compiled items back into `?name` and `...`."""
        restored: Tokens = []

        for item in compiled.items:
            for slot, identifier in compiled.binders:
                item = item.replace(f"(var {slot})", f"?{identifier}")
            restored.append(item.replace(f"(call {ELLIPSIS})", "..."))

        return restored


class ExprPattern(Pattern[str]):
    """A C expression pattern, searched with `search_expr`."""

    allows_ellipsis = False
    noun = "expression"

    def compile(self) -> str:
        """Returns the S-expression for `search_expr`."""
        return self._restore(compile_expr_pattern(self.rewritten))[0]


class StatementPattern(Pattern[Tokens]):
    """A C statement-list pattern, searched with `search_statements`."""

    allows_ellipsis = True
    noun = "statement"

    def compile(self) -> Tokens:
        """Returns the tokens for `search_statements`; each `...` is the token `"..."`."""
        return self._restore(compile_stmts_pattern(self.rewritten))


def compile_expr(text: str, *, wildcards: bool = True) -> str:
    """Compiles a C expression pattern into an S-expression for `search_expr`."""
    return ExprPattern(text, wildcards=wildcards).compile()


def compile_stmts(text: str) -> Tokens:
    """Compiles a C statement-list pattern into the tokens for `search_statements`."""
    return StatementPattern(text).compile()


def compile_side(text: str) -> str:
    """Compiles a rule side: one C statement when it ends in `;` or `}`, a C expression otherwise."""
    if not text.rstrip().endswith((";", "}")):
        return compile_expr(text, wildcards=False)

    tokens = StatementPattern(text, wildcards=False).compile()
    if len(tokens) != 1 or tokens[0] == "...":
        raise PatternError("A statement rule side must be exactly one statement")
    return tokens[0]
