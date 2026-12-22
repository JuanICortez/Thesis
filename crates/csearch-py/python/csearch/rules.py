import json
from dataclasses import dataclass
from pathlib import Path

from csearch import dsl

from ._native import RuleError
from .patterns import compile_expr
from .types import NativeRule, When


@dataclass(frozen=True)
class Rule:
    """A rewrite rule written with C-style sides: `?name` variables, expressions only."""

    name: str
    lhs: str
    rhs: str
    when: When | None = None
    lhs_tag: str | None = None
    rhs_tag: str | None = None

    def to_native(self) -> NativeRule:
        """Returns the rule in the dict form the native `add_rules` takes."""
        native: NativeRule = {
            "name": self.name,
            "lhs": compile_expr(self.lhs, wildcards=False),
            "rhs": compile_expr(self.rhs, wildcards=False),
        }

        if self.lhs_tag is not None:
            native["lhs_tag"] = self.lhs_tag
        if self.rhs_tag is not None:
            native["rhs_tag"] = self.rhs_tag
        if self.when is not None:
            native["when"] = self.when

        return native


def load_rules(path: str | Path) -> list[NativeRule]:
    """Reads a rule file and returns its rules as native dicts: `.json` as is, other formats through `dsl`."""

    if (filepath := Path(path)).suffix == ".json":
        with filepath.open(encoding="utf-8") as file:
            try:
                rules = json.load(file)
            except json.JSONDecodeError as error:
                raise RuleError(f"{filepath.absolute()}: {error}") from error

        if not isinstance(rules, list):
            raise RuleError(f"{filepath.absolute()}: expected a list of rules")

        return rules

    return [rule.to_native() for rule in dsl.load(path)]
