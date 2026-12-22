from __future__ import annotations

from pathlib import Path
from typing import TYPE_CHECKING

from .._native import RuleError

if TYPE_CHECKING:
    from ..rules import Rule


def load(path: str | Path) -> list[Rule]:
    """Reads a rule file in the user-facing format and returns its rules; no such format exists yet."""
    raise RuleError(f"no rule file format is available for {Path(path).suffix!r}")
