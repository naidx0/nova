import unittest
from metrics import launch_failures, sample_failures, launch_stages


class Metrics(unittest.TestCase):
    def test_startup_breakdown_does_not_discount_preinit_time(self):
        paired = {"launchToFrameMS": 1800, "firstFrameMS": 720,
                  "stagesMS": {"GateReady": 240, "PreviewLoaded": 430}}
        self.assertEqual(launch_stages(paired), (1080, 240, 190, 290))
        self.assertEqual(launch_stages({"launchToFrameMS": 550, "firstFrameMS": 400}),
                         (150, None, None, None))

    def test_paired_requires_a_saved_list_within_both_limits(self):
        empty = {"firstFrameMS": 450, "launchToFrameMS": 620, "build": "Release"}
        paired = {"firstFrameMS": 750, "launchToFrameMS": 999, "build": "Release",
                  "stagesMS": {"PreviewLoaded": 650, "SavedRowAppeared": 690}}
        self.assertFalse(launch_failures(empty, paired))
        for change in [{"firstFrameMS": 751}, {"launchToFrameMS": 1000},
                       {"stagesMS": {}}, {"stagesMS": {"PreviewLoaded": 755}}]:
            self.assertTrue(launch_failures(empty, paired | change))

    def test_paired_requires_an_optimized_build_and_an_actual_row_on_screen(self):
        empty = {"firstFrameMS": 450, "launchToFrameMS": 620, "build": "Release"}
        paired = {"firstFrameMS": 750, "launchToFrameMS": 999, "build": "Release",
                  "stagesMS": {"PreviewLoaded": 650, "SavedRowAppeared": 690}}
        self.assertFalse(launch_failures(empty, paired))
        self.assertTrue(launch_failures(empty | {"build": "Debug"}, paired))
        self.assertTrue(launch_failures(empty, paired | {"build": "Debug"}))
        early = paired["stagesMS"] | {"FirstCoreResponse": 710}
        self.assertTrue(launch_failures(empty, paired | {"stagesMS": early}))
        for timing in (None, 510, 760):
            stages = {"PreviewLoaded": 650}
            if timing is not None:
                stages["SavedRowAppeared"] = timing
            self.assertTrue(launch_failures(empty, paired | {"stagesMS": stages}))

    def test_sample_requires_16_seconds_and_accounts_for_each_miss(self):
        sample = {"elapsedMS": 16005, "frames": 957, "missed": 3,
                  "missedPerSecond": [0] * 15 + [3]}
        self.assertFalse(sample_failures(sample))
        for change in [{"elapsedMS": 15999}, {"missed": 4}, {"missedPerSecond": [3]}]:
            self.assertTrue(sample_failures(sample | change))
