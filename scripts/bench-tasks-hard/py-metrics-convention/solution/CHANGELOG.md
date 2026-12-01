# Changelog

## Unreleased

- Added: `parse_size` turns `10KB`, `1.5 MiB` or `512` into a byte count (units in README.md).

## 0.2.0 - 2026-09-14

- Added: `parse_rate` accepts `per` as well as `/` between the number and the unit.
- Fixed: `parse_rate` raises `InvalidRate` instead of `ValueError` on a unit it does not know.

## 0.1.0 - 2026-08-01

- Added: `parse_rate`.
