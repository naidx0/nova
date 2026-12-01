"""Text helpers. See README.md."""


def is_palindrome(text):
    kept = [c.lower() for c in str(text) if c.isalnum()]
    return kept == kept[::-1]
