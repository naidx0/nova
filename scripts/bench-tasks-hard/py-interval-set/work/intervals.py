"""A set of integers kept as half-open intervals (see README.md)."""


class IntervalSet:
    def __init__(self, pairs=()):
        raise NotImplementedError

    def add(self, start, end):
        raise NotImplementedError

    def remove(self, start, end):
        raise NotImplementedError

    def __contains__(self, x):
        raise NotImplementedError

    def __iter__(self):
        raise NotImplementedError

    def __len__(self):
        raise NotImplementedError
