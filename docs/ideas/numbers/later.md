# For the version after 0.0.12

**The first jump to the beginning of a talk with many tiles.** In a talk of 100 answers with code and tiles in which nothing can be changed, the first jump from the end to the beginning takes 13 to 14 ms in place of 9 to 10 (a debug build, two runs each, beside 047fd41b). A picture while scrolling costs the same, 0.90 to 0.98 ms beside 0.93. Not looked for yet: where those 4 ms go. First guess: the fixed tiles are drawn by the code for numbers one can change too, and could be left to the simpler one when nothing in the answer can be changed.

**Left out of 0.0.12 on purpose:** a week as an answer, and `from` under numbers. A unit in the middle of a rule (`24 GB - 9 GB`) is not read, behind the rule (`| GB`) it is.
