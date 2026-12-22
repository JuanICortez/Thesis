from ._native import *
from ._native import __version__  # noqa: F401

# Imported after the native star import so the Python result classes replace the native ones.
from .results import Match, Span, StatementMatch
from .rules import Rule, load_rules
from .searcher import Searcher

__all__ = ["Match", "Rule", "Searcher", "Span", "StatementMatch", "load_rules"]
