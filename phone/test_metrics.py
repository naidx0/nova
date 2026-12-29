import unittest
from metrics import launch_failures, sample_failures


class Metrics(unittest.TestCase):
    def test_paired_requires_a_saved_list_within_both_limits(self):
        empty = {"firstFrameMS": 450, "launchToFrameMS": 620}
        paired = {"firstFrameMS": 750, "launchToFrameMS": 999,
                  "stagesMS": {"PreviewLoaded": 650}}
        self.assertFalse(launch_failures(empty, paired))
        for change in [{"firstFrameMS": 751}, {"launchToFrameMS": 1000},
                       {"stagesMS": {}}, {"stagesMS": {"PreviewLoaded": 755}}]:
            self.assertTrue(launch_failures(empty, paired | change))

    def test_sample_requires_16_seconds_and_accounts_for_each_miss(self):
        sample = {"elapsedMS": 16005, "frames": 957, "missed": 3,
                  "missedPerSecond": [0] * 15 + [3]}
        self.assertFalse(sample_failures(sample))
        for change in [{"elapsedMS": 15999}, {"missed": 4}, {"missedPerSecond": [3]}]:
            self.assertTrue(sample_failures(sample | change))
