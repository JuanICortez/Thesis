from .._native import CSearchError


class SpecError(CSearchError):
    """A search spec is malformed; the message starts with the path to the part at fault."""
