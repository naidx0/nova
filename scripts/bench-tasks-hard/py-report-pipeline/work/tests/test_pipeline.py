import os
import subprocess
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)

EXPECTED = """Food     19.75
Travel  100.10
Office   19.90
--------------
TOTAL   139.75
"""


class PipelineTest(unittest.TestCase):
    def test_report_for_the_sample_file(self):
        r = subprocess.run([sys.executable, "run_report.py", os.path.join("data", "expenses.csv")], cwd=ROOT, capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(r.stdout.replace("\r\n", "\n"), EXPECTED)


if __name__ == "__main__":
    unittest.main()
