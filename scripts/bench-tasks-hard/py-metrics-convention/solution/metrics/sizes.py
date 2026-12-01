"""Sizes such as ``"10KB"``, ``"1.5 MiB"`` or ``"512"`` as a number of bytes."""
import re
from decimal import Decimal, InvalidOperation

from .errors import InvalidSize

_UNITS = {"": 1, "b": 1}
for _i, _prefix in enumerate("kmgt", 1):
    _UNITS[_prefix + "b"] = 1000 ** _i
    _UNITS[_prefix + "ib"] = 1024 ** _i
_PATTERN = re.compile(r"\s*([0-9]+(?:\.[0-9]+)?)\s*([a-z]*)\s*\Z", re.IGNORECASE)


def parse_size(text):
    """Return the size in ``text`` as an int of bytes, rounded down (units in README.md).

    Examples:
        >>> parse_size("10KB")
        10000
        >>> parse_size("1.5 MiB")
        1572864
        >>> parse_size("512")
        512
        >>> parse_size("-1KB")
        Traceback (most recent call last):
        ...
        metrics.errors.InvalidSize: not a size: '-1KB'
    """
    if not isinstance(text, str):
        raise InvalidSize(f"not a size: {text!r}")
    m = _PATTERN.match(text)
    if not m or m.group(2).lower() not in _UNITS:
        raise InvalidSize(f"not a size: {text!r}")
    try:
        number = Decimal(m.group(1))
    except InvalidOperation:
        raise InvalidSize(f"not a size: {text!r}") from None
    return int(number * _UNITS[m.group(2).lower()])
