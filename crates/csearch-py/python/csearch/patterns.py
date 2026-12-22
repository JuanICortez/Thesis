import itertools
import re

from ._native import PatternError, compile_expr_pattern, compile_stmts_pattern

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


def _reject_unusable(text: str) -> None:
    """Raises `PatternError` for an empty pattern or one that uses the reserved prefix."""
    if PREFIX in text:
        raise PatternError(f"a pattern may not contain the reserved prefix {PREFIX!r}")
    if not text.strip():
        raise PatternError("the pattern is empty")


def substitute(text: str, allow_ellipsis: bool) -> str:
    """Rewrites `_`, `?name` and `...` in a pattern into plain C that the Rust compiler accepts."""
    _reject_unusable(text)
    wildcards = itertools.count()

    def replace(match: "re.Match[str]") -> str:
        kind = match.lastgroup
        if kind == "unterminated":
            raise PatternError(f"missing closing quote ({match.group()})")
        if kind == "ellipsis":
            if not allow_ellipsis:
                raise PatternError("`...` is only allowed in a statement pattern")
            return ELLIPSIS + "();"
        if kind == "word" and match.group() == "_":
            return f"{WILDCARD}{next(wildcards)}"
        return match.group(kind)

    return _TOKEN.sub(replace, text)


def _restore(compiled, items: list[str]) -> list[str]:
    """Turns the slots and the ellipsis marker in compiled items back into `?name` and `...`."""
    restored = []
    for item in items:
        for slot, identifier in compiled.binders:
            item = item.replace(f"(var {slot})", f"?{identifier}")
        restored.append(item.replace(f"(call {ELLIPSIS})", "..."))
    return restored


def compile_expr(text: str, *, wildcards: bool = True) -> str:
    """Compiles a C expression with `_` and `?name` holes into an S-expression for `search_expr`."""
    rewritten = substitute(text, False)
    if not wildcards and WILDCARD in rewritten:
        raise PatternError("`_` is not allowed here; name the variable with `?name`")
    compiled = compile_expr_pattern(rewritten)
    return _restore(compiled, compiled.items)[0]


def compile_stmts(text: str) -> list[str]:
    """Compiles C statements with `_`, `?name` and `...` holes into the tokens for `search_statements`."""
    compiled = compile_stmts_pattern(substitute(text, True))
    return _restore(compiled, compiled.items)
