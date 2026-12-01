import os, sys
sys.path.insert(0, os.getcwd())
from text import is_palindrome
assert is_palindrome("A man, a plan, a canal: Panama") is True
assert is_palindrome("race a car") is False
assert is_palindrome("") is True
assert is_palindrome("No 'x' in Nixon") is True
assert is_palindrome("12321") is True
assert is_palindrome("1231") is False
print("ok")
