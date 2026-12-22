from collections.abc import Callable, Collection, Sequence
from functools import partial
from pathlib import Path
from typing import NamedTuple, cast

import yaml

from csearch._native import CSearchError
from csearch.patterns import ExprPattern, StatementPattern, compile_expr
from csearch.rules import Rule

from csearch.types import When, YamlMapping

from .errors import SpecError
from .spec import Limits, SearchSpec, Source

_TOP = {"config", "source", "pattern", "rules"}
_CONFIG = {"node-limit", "iter-limit", "time-limit"}
_RULE = {"name", "lhs", "rhs", "when", "lhs_tag", "rhs_tag"}


def _mapping(value: object, where: str, allowed: Collection[str]) -> YamlMapping:
    """Returns `value` if it is a mapping whose keys are all in `allowed`, else raises `SpecError`."""
    if not isinstance(value, dict):
        raise SpecError(f"{where}: expected a mapping")
    for key in value:
        if key not in allowed:
            raise SpecError(
                f"{where}.{key}: unknown key" if where else f"{key}: unknown key"
            )
    return value


def _text(value: object, where: str) -> str:
    """Returns `value` if it is a string, else raises `SpecError`."""
    if not isinstance(value, str):
        raise SpecError(f"{where}: expected text")
    return value


class Choice(NamedTuple):
    """The one key present out of several allowed ones, and its value."""

    key: str
    value: object


def _exactly_one(section: str, mapping: YamlMapping, keys: Sequence[str]) -> Choice:
    """Returns the one key from `keys` present in `mapping` with its value; raises `SpecError` otherwise."""
    present = [key for key in keys if key in mapping]
    if len(present) != 1:
        raise SpecError(f"{section}: give exactly one of {', '.join(keys)}")
    return Choice(present[0], mapping[present[0]])


def _check_c(compile_it: Callable[[], object], where: str) -> None:
    """Runs `compile_it`, turning a csearch error into a `SpecError` that names `where`."""
    try:
        compile_it()
    except CSearchError as error:
        raise SpecError(f"{where}: {error}") from error


def _source(data: YamlMapping, base: Path) -> Source:
    section = _mapping(data.get("source", {}), "source", {"filepath", "embedded"})
    key, value = _exactly_one("source", section, ("filepath", "embedded"))
    value = _text(value, f"source.{key}")
    return Source.file(base / value) if key == "filepath" else Source.embedded(value)


def _pattern(data: YamlMapping) -> ExprPattern | StatementPattern:
    section = _mapping(data.get("pattern", {}), "pattern", {"expression", "statement"})
    key, value = _exactly_one("pattern", section, ("expression", "statement"))
    value = _text(value, f"pattern.{key}")
    pattern = ExprPattern(value) if key == "expression" else StatementPattern(value)
    _check_c(pattern.compile, f"pattern.{key}")
    return pattern


def _limits(data: YamlMapping) -> Limits:
    section = _mapping(data.get("config", {}), "config", _CONFIG)
    return Limits(**{key.replace("-", "_"): value for key, value in section.items()})


def _rule(item: object, index: int) -> Rule:
    where = f"rules[{index}]"
    fields = _mapping(item, where, _RULE)
    for key in ("name", "lhs", "rhs"):
        if key not in fields:
            raise SpecError(f"{where}.{key}: required")
    texts = {
        key: _text(fields[key], f"{where}.{key}")
        for key in ("name", "lhs", "rhs", "lhs_tag", "rhs_tag")
        if key in fields
    }
    for side in ("lhs", "rhs"):
        _check_c(partial(compile_expr, texts[side], wildcards=False), f"{where}.{side}")
    when = fields.get("when")
    if when is not None and not isinstance(when, dict):
        raise SpecError(f"{where}.when: expected a mapping")
    return Rule(when=cast(When | None, when), **texts)


def _rules(data: YamlMapping) -> tuple[Rule, ...]:
    items = data.get("rules", [])
    if not isinstance(items, list):
        raise SpecError("rules: expected a list")
    return tuple(_rule(item, index) for index, item in enumerate(items))


def read_spec(path: str | Path) -> SearchSpec:
    """Reads and validates the YAML file at `path` into a `SearchSpec`."""
    path = Path(path)
    try:
        with path.open(encoding="utf-8") as file:
            data = yaml.safe_load(file)
    except OSError as error:
        raise SpecError(f"{path.absolute()}: {error.strerror}") from error
    except UnicodeDecodeError as error:
        raise SpecError(f"{path.absolute()}: not a UTF-8 text file ({error.reason})") from error
    except yaml.YAMLError as error:
        raise SpecError(f"{path.absolute()}: invalid YAML: {error}") from error
    if not isinstance(data, dict):
        raise SpecError(f"{path.absolute()}: expected a mapping at the top level")
    _mapping(data, "", _TOP)
    base = Path(path).resolve().parent
    return SearchSpec(_source(data, base), _pattern(data), _rules(data), _limits(data))
