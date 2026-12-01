"""Parsers for monitoring values. See AGENTS.md before changing anything."""
from .errors import InvalidRate, InvalidSize, MetricsError
from .rates import parse_rate
from .sizes import parse_size

# Modules whose doctests tests/test_doctests.py runs.
MODULES = ["metrics.rates", "metrics.sizes"]

__all__ = ["InvalidRate", "InvalidSize", "MetricsError", "parse_rate", "parse_size"]
