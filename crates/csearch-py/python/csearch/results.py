from collections.abc import Sequence
from dataclasses import dataclass
from typing import Self

from ._native import Match as NativeMatch
from ._native import StatementMatch as NativeStatementMatch


@dataclass(frozen=True)
class Span:
    """A stretch of source: character offsets, then the 1-based line and column of `start`, and the text."""

    start: int
    end: int
    line: int
    column: int
    text: str

    @classmethod
    def from_offsets(cls, src: str, start: int, end: int) -> Self:
        """Builds the span of `src` between two character offsets."""
        line_start = src.rfind("\n", 0, start) + 1

        return cls(
            start,
            end,
            src.count("\n", 0, start) + 1,
            start - line_start + 1,
            src[start:end],
        )


@dataclass(frozen=True)
class Match:
    """An expression match: every place the matched shape occurs."""

    spans: list[Span]

    @classmethod
    def from_native(cls, src: str, native: NativeMatch) -> Self:
        """Converts a native expression match."""
        return cls([Span.from_offsets(src, start, end) for start, end in native.spans])


@dataclass(frozen=True)
class StatementMatch:
    """A statement-sequence match: one list of spans per pattern element (empty for `...`)."""

    elements: list[list[Span]]

    @property
    def spans(self) -> list[Span]:
        """Every span of every element, in pattern order."""
        return [span for element in self.elements for span in element]

    @classmethod
    def from_native(
        cls, src: str, native: NativeStatementMatch, tokens: Sequence[str] | None = None
    ) -> Self:
        """Converts a native statement match; with the pattern `tokens`, each `...` gets an empty element."""
        converted = (
            [Span.from_offsets(src, start, end) for start, end in element]
            for element in native.spans
        )
        if tokens is None:
            return cls(list(converted))
        return cls([[] if token == "..." else next(converted) for token in tokens])
