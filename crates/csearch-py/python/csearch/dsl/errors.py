from .._native import CSearchError


class SpecError(CSearchError):
    """A search spec is malformed; the message starts with the path to the part at fault."""


class SkippedError(CSearchError):
    """A spec's source has items the tool cannot model; the message lists each one."""
