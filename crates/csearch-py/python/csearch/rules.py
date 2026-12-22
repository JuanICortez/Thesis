import json
import os
from dataclasses import dataclass
from typing import Optional

from . import dsl
from ._native import RuleError
from .patterns import compile_expr


@dataclass(frozen=True)
class Rule:
    """A rewrite rule written with C-style sides: `?name` variables, expressions only."""

    name: str
    lhs: str
    rhs: str
    when: Optional[dict] = None
    lhs_tag: Optional[str] = None
    rhs_tag: Optional[str] = None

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


def load_rules(path: "str | os.PathLike") -> list:
    """Reads a rule file and returns its rules as native dicts: `.json` as is, other formats through `dsl`."""
    if os.fspath(path).endswith(".json"):
        with open(path, encoding="utf-8") as file:
            try:
                rules = json.load(file)
            except json.JSONDecodeError as error:
                raise RuleError(f"{os.fspath(path)}: {error}") from error
        if not isinstance(rules, list):
            raise RuleError(f"{os.fspath(path)}: expected a list of rules")
        return rules
    return [rule.to_native() for rule in dsl.load(path)]
