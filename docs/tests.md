# Tests that need a browser

Tests that share one browser, each with a context of its own (`browser.newContext()`), need about half of the memory of one browser for each test: eight held 360 MB instead of 670, with 13 programs instead of 48.
