import os, sys
sys.path.insert(0, os.getcwd())
from chunks import chunk
assert chunk([1, 2, 3, 4, 5], 2) == [[1, 2], [3, 4], [5]]
assert chunk([1, 2, 3, 4], 2) == [[1, 2], [3, 4]]
assert chunk([], 3) == []
assert chunk([1], 3) == [[1]]
assert chunk(range(7), 3) == [[0, 1, 2], [3, 4, 5], [6]]
print("ok")
