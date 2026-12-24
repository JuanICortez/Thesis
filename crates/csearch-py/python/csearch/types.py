from typing import Any, NamedTuple, NotRequired, TypedDict


class When(TypedDict):
    """A rule condition: the condition's name and the variables it is applied to."""

    condition: str
    args: list[str]


class NativeRule(TypedDict):
    """A rewrite rule in the dict form the native `add_rules` takes: S-expression sides."""

    name: str
    lhs: str
    rhs: str
    lhs_tag: NotRequired[str]
    rhs_tag: NotRequired[str]
    when: NotRequired[When]


class Skipped(NamedTuple):
    """An item left out of the search: its name (if it has one), the unsupported construct and its 1-based line."""

    name: str | None
    kind: str
    line: int


type OffsetPair = tuple[int, int]
"""A (start, end) pair of character offsets into the source."""

type Tokens = list[str]
"""The tokens of a compiled statement pattern, one per statement; `"..."` is a gap."""

type YamlMapping = dict[str, Any]
"""A mapping as `yaml.safe_load` returns it."""
