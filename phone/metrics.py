"""Acceptance checks for display callbacks after all visual evidence is collected."""
import json
import sys
from pathlib import Path

def failures(report):
    problems = []
    if not 0 < report["launchToFrameMS"] < 1000:
        problems.append("Cold launch took at least one second.")
    if report["words"] != 10000 or report["liveUpdates"] < 2:
        problems.append("Incomplete 10,000 word stream.")
    if report["control"]["missed"] < 1 or report["stream"]["frames"] < 2:
        problems.append("Frame measurement has no usable control or sample.")
    if report["stream"]["missed"] != 0:
        problems.append(f'Missed {report["stream"]["missed"]} display callbacks during streaming.')
    if report["emptyFrameMS"] <= 0 or not 0 < report["firstFrameRatio"] <= 2:
        problems.append("Launch exceeded twice the empty SwiftUI control.")
    if report["firstFrameMS"] - report["emptyFrameMS"] > 300:
        problems.append("First content exceeded the empty SwiftUI control by more than 300 ms.")
    if report["finishedRowRedraws"] or report["closedBlockRedraws"] or not report["closedBlocksRendered"]:
        problems.append("No proof of stable completed rows during streaming.")
    return problems


def launch_stages(run):
    """Split the reported cold start without changing the end-to-end limit."""
    before = run["launchToFrameMS"] - run["firstFrameMS"]
    stages = run.get("stagesMS", {})
    gate, preview = stages.get("GateReady"), stages.get("PreviewLoaded")
    to_preview = preview - gate if gate is not None and preview is not None else None
    to_display = run["firstFrameMS"] - preview if preview is not None else None
    return tuple(round(ms) if ms is not None else None for ms in (before, gate, to_preview, to_display))


def launch_failures(empty, paired):
    problems = []
    for run in (empty, paired):
        if run.get("build") != "Release":
            problems.append("Launch sample did not come from a Release build.")
        if not 0 < run["firstFrameMS"] <= run["launchToFrameMS"]:
            problems.append("Missing launch timing.")
    if not 0 < paired.get("stagesMS", {}).get("PreviewLoaded", 0) <= paired["firstFrameMS"]:
        problems.append("No saved list before the first display callback.")
    stages = paired.get("stagesMS", {})
    if not 0 < stages.get("PreviewLoaded", 0) <= stages.get("SavedRowAppeared", 0) <= paired["firstFrameMS"]:
        problems.append("No saved chat row appeared before display.")
    if stages.get("FirstCoreResponse", paired["firstFrameMS"]) < paired["firstFrameMS"]:
        problems.append("Live desk replaced the saved chats before display.")
    if paired["launchToFrameMS"] >= 1000:
        problems.append("Paired cold launch took at least one second.")
    if paired["firstFrameMS"] - empty["firstFrameMS"] > 300:
        problems.append("Saved list took over 300 ms longer than the empty app.")
    return problems


def sample_failures(sample):
    buckets = sample.get("missedPerSecond", [])
    if sample["elapsedMS"] < 16000 or sample["frames"] < 2 or len(buckets) < 16:
        return ["Less than 16 seconds of display callbacks."]
    if sum(buckets) != sample["missed"]:
        return ["Missed callbacks do not match the per-second counts."]
    return []


if __name__ == "__main__":
    out = Path(sys.argv[1])
    report = json.loads((out / "frame-probe.json").read_text())
    problems = failures(report)
    with (out / "summary.md").open("a") as summary:
        for name in ("stream", "idle"):
            sample = report[name]
            problems.extend(f"{name} {error}" for error in sample_failures(sample))
            print(name, "missed callbacks by second", sample["missedPerSecond"], file=summary)
        for index in range(1, 4):
            empty, paired = [json.loads((out / f"{name}-{index}.json").read_text())
                             for name in ("empty", "paired")]
            print(f"Start {index}, empty and paired in ms", file=summary)
            for key in ("launchToFrameMS", "firstFrameMS"):
                print(key, round(empty[key]), round(paired[key]), file=summary)
            print("Before app init, empty and paired", launch_stages(empty)[0], launch_stages(paired)[0], file=summary)
            print("Paired app init to gate, gate to preview, preview to display", *launch_stages(paired)[1:], file=summary)
            print("Paired stages in ms", {k: round(v) for k,v in paired.get("stagesMS", {}).items()}, file=summary)
            problems.extend(f"Start {index} {error}" for error in launch_failures(empty, paired))
        if problems:
            print(*problems, sep="\n", file=summary)
    if problems:
        sys.exit("\n".join(problems))
