from dataclasses import dataclass


@dataclass(frozen=True)
class Span:
    """A stretch of source: character offsets, then the 1-based line and column of `start`, and the text."""

    start: int
    end: int
    line: int
    column: int
    text: str


@dataclass(frozen=True)
class Match:
    """An expression match: every place the matched shape occurs."""

    spans: list[Span]


@dataclass(frozen=True)
class StatementMatch:
    """A statement-sequence match: one list of spans per pattern element (empty for `...`)."""

    elements: list[list[Span]]

    @property
    def spans(self) -> list[Span]:
        """Every span of every element, in pattern order."""
        return [span for element in self.elements for span in element]


def make_spans(src: str, pairs: list[tuple[int, int]]) -> list[Span]:
    """Builds a `Span` for each (start, end) character-offset pair of `src`."""
    spans = []
    for start, end in pairs:
        line_start = src.rfind("\n", 0, start) + 1
        spans.append(
            Span(
                start,
                end,
                src.count("\n", 0, start) + 1,
                start - line_start + 1,
                src[start:end],
            )
        )
    return spans


def make_match(src: str, native) -> Match:
    """Converts a native expression match into a `Match`."""
    return Match(make_spans(src, native.spans))


def make_statement_match(
    src: str, native, tokens: list | None = None
) -> StatementMatch:
    """Converts a native statement match; with the pattern `tokens`, each `...` gets an empty element."""
    elements = iter(native.spans)
    if tokens is None:
        return StatementMatch([make_spans(src, element) for element in elements])
    return StatementMatch(
        [[] if token == "..." else make_spans(src, next(elements)) for token in tokens]
    )
