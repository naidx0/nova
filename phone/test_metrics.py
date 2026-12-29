import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from metrics import launch_failures, sample_failures, launch_stages


class Metrics(unittest.TestCase):
    def test_unpaired_and_all_three_paired_starts_keep_their_real_launch_times(self):
        control = {"build": "Release", "launchToFrameMS": 620, "firstFrameMS": 450, "swiftEntryToProbeMS": 60}
        paired = dict(control, launchToFrameMS=999, firstFrameMS=750, swiftEntryToProbeMS=99,
                      stagesMS={"GateReady": 300, "PreviewLoaded": 650, "SavedRowAppeared": 690})
        stream = {"elapsedMS": 16000, "frames": 960, "missed": 0, "missedPerSecond": [0] * 16}
        interactions = {name: {"frames": 59, "samples": 1, "longestGapMS": 17}
                        for name in ["keyboard", "enterChat", "leaveChat", "finish"]}
        stream["longestGapMS"] = 17
        unpaired = dict(control, interactions=interactions, launchToFrameMS=900, firstFrameMS=600, swiftEntryToProbeMS=100,
                        emptyFrameMS=450, firstFrameRatio=600/450, words=10000, liveUpdates=200,
                        stream=stream, idle=stream, control={"missed": 10}, finishedRowRedraws=0,
                        closedBlockRedraws=0, closedBlocksRendered=199, closedDuringStream=198)
        with tempfile.TemporaryDirectory() as folder:
            out = Path(folder)
            def save(name, report):
                (out / f"{name}.json").write_text(json.dumps(report))

            def check(success):
                summary = out / "summary.md"
                summary.write_text("")
                result = subprocess.run([sys.executable, str(Path(__file__).with_name("metrics.py")), folder],
                                        capture_output=True, text=True)
                self.assertEqual(result.returncode == 0, success, result.stderr)
                self.assertNotIn("Traceback", result.stderr)
                return summary.read_text()

            save("empty-0", control)
            save("frame-probe", unpaired)
            for number in (1, 3):
                save(f"empty-{number}", control)
                save(f"paired-{number}", paired)
            incomplete = check(False)
            self.assertIn("empty and unpaired", incomplete)
            self.assertIn("launchToFrameMS 620 900", incomplete)
            self.assertIn("firstFrameMS 450 600", incomplete)
            self.assertIn("Launch request to Swift entry 110 200", incomplete)
            self.assertIn("Swift entry to probe 60 100", incomplete)
            self.assertIn("In process less empty control, ms 150", incomplete)
            self.assertIn("In process less empty control, ms 300", incomplete)
            self.assertIn("Launch less empty control, ms 379", incomplete)
            self.assertIn("Missing paired-2.json", incomplete)
            self.assertIn("Start 3, empty and paired", incomplete)
            save("empty-2", control)
            save("paired-2", paired)
            self.assertEqual(check(True).count("launchToFrameMS 620 999"), 3)
            save("frame-probe", dict(unpaired, interactions=dict(interactions, keyboard={"frames": 59, "samples": 1, "longestGapMS": 34})))
            self.assertIn("keyboard", check(False))
            save("frame-probe", dict(unpaired, closedDuringStream=0))
            self.assertIn("while still streaming", check(False))
            save("frame-probe", dict(unpaired, interactions={}))
            self.assertIn("enterChat", check(False))
            save("frame-probe", unpaired)
            save("paired-2", dict(paired, launchToFrameMS=1000))
            self.assertIn("Paired cold launch took at least one second", check(False))
            save("paired-2", paired)
            save("frame-probe", dict(unpaired, launchToFrameMS=1000))
            self.assertIn("Cold launch took at least one second", check(False))
            save("frame-probe", unpaired)
            save("empty-0", dict(control, swiftEntryToProbeMS=171))
            self.assertIn("empty-0", check(False))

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

    def test_scroll_requires_real_motion_and_reports_cpu_apart_from_cadence(self):
        good = {"messages": 2000, "frames": 120, "gestures": 3, "points": 2100,
                "mainThreadCPUP95MS": 7.99, "displayIntervalP95MS": 16.67, "maxIntervalMS": 33}
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "scroll.json"
            def verify(sample):
                if sample is not None:
                    path.write_text(json.dumps(sample))
                return subprocess.run([sys.executable, str(Path(__file__).with_name("scroll_metrics.py")), path],
                                      capture_output=True, text=True)
            self.assertNotEqual(verify(None).returncode, 0)
            result = verify(good)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("7.99", result.stdout)
            self.assertIn("16.67", result.stdout)
            for key, value in (("messages", 1999), ("frames", 19), ("gestures", 0), ("points", 0),
                               ("mainThreadCPUP95MS", 8), ("maxIntervalMS", 16), ("maxIntervalMS", 33.1), ("displayIntervalP95MS", 0)):
                failure = verify(good | {key: value})
                self.assertNotEqual(failure.returncode, 0, key)
                self.assertIn(key, failure.stdout)
