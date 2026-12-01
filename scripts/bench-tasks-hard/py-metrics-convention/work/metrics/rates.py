"""Rates such as ``"120/s"`` or ``"3.5 per minute"`` as events per second."""
import re

from .errors import InvalidRate

_UNITS = {"s": 1, "sec": 1, "second": 1, "m": 60, "min": 60, "minute": 60, "h": 3600, "hr": 3600, "hour": 3600}
_PATTERN = re.compile(r"\s*([0-9]+(?:\.[0-9]+)?)\s*(?:/|per)\s*([a-z]+)\s*\Z", re.IGNORECASE)


def parse_rate(text):
    """Return the rate in ``text`` as a float of events per second.

    Examples:
        >>> parse_rate("120/s")
        120.0
        >>> parse_rate("3 per minute")
        0.05
        >>> parse_rate("1/fortnight")
        Traceback (most recent call last):
        ...
        metrics.errors.InvalidRate: not a rate: '1/fortnight'
    """
    if not isinstance(text, str):
        raise InvalidRate(f"not a rate: {text!r}")
    m = _PATTERN.match(text)
    if not m or m.group(2).lower() not in _UNITS:
        raise InvalidRate(f"not a rate: {text!r}")
    return float(m.group(1)) / _UNITS[m.group(2).lower()]
