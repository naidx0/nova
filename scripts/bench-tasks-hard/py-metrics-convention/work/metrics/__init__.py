"""Parsers for monitoring values. See AGENTS.md before changing anything."""
from .errors import InvalidRate, MetricsError
from .rates import parse_rate

# Modules whose doctests tests/test_doctests.py runs.
MODULES = ["metrics.rates"]

__all__ = ["InvalidRate", "MetricsError", "parse_rate"]
