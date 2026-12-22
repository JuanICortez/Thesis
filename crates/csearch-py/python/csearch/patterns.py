import re

from ._native import PatternError

PREFIX = "__csearch_"
WILDCARD = PREFIX + "w"
ELLIPSIS = PREFIX + "ellipsis"

_IDENTIFIER = re.compile(r"[A-Za-z_][A-Za-z0-9_]*")


def _skip_literal(text: str, i: int) -> int:
    """Returns the index just past the string or character literal starting at `i`, or `i` if none starts there."""
    quote = text[i]
    if quote not in ('"', "'"):
        return i

    pos = i + 1
    while (end_idx := text.find(quote, pos)) != -1:
        backslashes = 0
        k = end_idx - 1
        while k >= i and text[k] == "\\":
            backslashes += 1
            k -= 1

        if backslashes % 2 == 0:
            return end_idx + 1

        pos = end_idx + 1

    raise PatternError(f"Missing closing quote ({quote}) for string")


def substitute(text: str, allow_ellipsis: bool) -> str:
    """Rewrites `_`, `?name` and `...` in a pattern into plain C that the Rust compiler accepts."""
    if PREFIX in text:
        raise PatternError(f"a pattern may not contain the reserved prefix {PREFIX!r}")
    if not text.strip():
        raise PatternError("the pattern is empty")
    out: list[str] = []
    wildcards = 0
    i = 0
    while i < len(text):
        skipped = _skip_literal(text, i)
        if skipped != i:
            out.append(text[i:skipped])
            i = skipped
        elif text.startswith("...", i):
            if not allow_ellipsis:
                raise PatternError("`...` is only allowed in a statement pattern")
            out.append(ELLIPSIS + "();")
            i += 3
        elif text[i] == "?" and (match := _IDENTIFIER.match(text, i + 1)):
            out.append(match.group())
            i = match.end()
        elif match := _IDENTIFIER.match(text, i):
            word = match.group()
            if word == "_":
                word = f"{WILDCARD}{wildcards}"
                wildcards += 1
            out.append(word)
            i = match.end()
        else:
            out.append(text[i])
            i += 1
    return "".join(out)
