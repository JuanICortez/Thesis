from pathlib import Path

from .._native import RuleError


def load(path):
    """Reads a rule file in the user-facing format and returns its rules; no such format exists yet."""
    raise RuleError(f"no rule file format is available for {Path(path).suffix!r}")
