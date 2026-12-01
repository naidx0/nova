"""Errors raised by the parsers. Every invalid input raises a subclass of MetricsError (AGENTS.md, rule 2)."""


class MetricsError(ValueError):
    """Base class for every error this package raises on bad input."""


class InvalidRate(MetricsError):
    """A rate string that parse_rate does not understand."""


class InvalidSize(MetricsError):
    """A size string that parse_size does not understand."""
