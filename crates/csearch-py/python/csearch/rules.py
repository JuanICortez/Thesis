import json
from dataclasses import dataclass
from pathlib import Path

from csearch import dsl

from ._native import RuleError
from .patterns import compile_expr


@dataclass(frozen=True)
class Rule:
    """A rewrite rule written with C-style sides: `?name` variables, expressions only."""

    name: str
    lhs: str
    rhs: str
    when: dict | None = None
    lhs_tag: str | None = None
    rhs_tag: str | None = None

    def to_native(self) -> dict:
        """Returns the rule in the dict form the native `add_rules` takes."""
        native = {
            "name": self.name,
            "lhs": compile_expr(self.lhs, wildcards=False),
            "rhs": compile_expr(self.rhs, wildcards=False),
        }

        for key in ("lhs_tag", "rhs_tag", "when"):
            if getattr(self, key) is not None:
                native[key] = getattr(self, key)

        return native


def load_rules(path: str | Path) -> list:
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
