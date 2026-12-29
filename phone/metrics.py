"""Acceptance checks for display callbacks after all visual evidence is collected."""
import json
import math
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
    if not 0 < report["stream"].get("longestGapMS", 0) <= 33:
        problems.append("Missing or over 33 ms gap during the stream.")
    for name in ("keyboard", "enterChat", "leaveChat", "finish"):
        window = report.get("interactions", {}).get(name, {})
        if window.get("samples", 0) < 1 or window.get("frames", 0) < 2:
            problems.append(f"Missing {name} display callbacks.")
        elif not 0 < window.get("longestGapMS", 0) <= 33:
            problems.append(f"{name} gap exceeded 33 ms.")
    if report["emptyFrameMS"] <= 0 or not 0 < report["firstFrameRatio"] <= 2:
        problems.append("Launch exceeded twice the empty SwiftUI control.")
    if report["firstFrameMS"] - report["emptyFrameMS"] > 300:
        problems.append("First content exceeded the empty SwiftUI control by more than 300 ms.")
    if not 0 < report.get("closedDuringStream", 0) <= report["closedBlocksRendered"]:
        problems.append("No completed paragraph appeared while still streaming.")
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
    if paired["launchToFrameMS"] - empty["launchToFrameMS"] >= 500:
        problems.append("Saved list launch delta reached 500 ms.")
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


def read_launch(out, name, problems):
    path = out / f"{name}.json"
    if not path.is_file():
        problems.append(f"Missing {path.name}.")
        return None
    try:
        run = json.loads(path.read_text())
        total, inside, entry = run["launchToFrameMS"], run["firstFrameMS"], run["swiftEntryToProbeMS"]
        if not all(map(math.isfinite, (total, inside, entry))) or not (inside > 0 and 0 <= entry <= total - inside):
            raise ValueError
    except (ValueError, TypeError, KeyError):
        problems.append(f"Incomplete or inconsistent launch timing in {path.name}.")
        return None
    if run.get("build") != "Release":
        problems.append(f"{path.name} did not come from a Release build.")
    return run


def compare(summary, index, empty, run):
    title = "paired" if index else "unpaired"
    print(f"Start {index}, empty and {title} in ms", file=summary)
    for key in ("launchToFrameMS", "firstFrameMS"):
        print(key, round(empty[key]), round(run[key]), file=summary)
    # The request also includes XCTest and process launch. Keep it all in the total.
    before = [r["launchToFrameMS"] - r["firstFrameMS"] for r in (empty, run)]
    entries = [r["swiftEntryToProbeMS"] for r in (empty, run)]
    print("Launch request to Swift entry", *(round(b - e) for b, e in zip(before, entries)), file=summary)
    print("Swift entry to probe", *map(round, entries), file=summary)
    print("Before app probe", *map(round, before), file=summary)
    print("In process less empty control, ms", round(run["firstFrameMS"] - empty["firstFrameMS"]), file=summary)
    print("Launch less empty control, ms", round(run["launchToFrameMS"] - empty["launchToFrameMS"]), file=summary)
    if index:
        print("Paired probe to gate, gate to preview, preview to display", *launch_stages(run)[1:], file=summary)
    print(title.capitalize(), "stages in ms", {k: round(v) for k, v in run.get("stagesMS", {}).items()}, file=summary)


if __name__ == "__main__":
    out = Path(sys.argv[1])
    problems = []
    with (out / "summary.md").open("a") as summary:
        empty = read_launch(out, "empty-0", problems)
        report = read_launch(out, "frame-probe", problems)
        if empty and report:
            compare(summary, 0, empty, report)
            if report.get("emptyFrameMS") != empty["firstFrameMS"]:
                problems.append("The unpaired control differs from empty-0.json.")
        if report:
            try:
                print("Interaction windows", report.get("interactions", {}), file=summary)
                problems.extend(failures(report))
                for name in ("stream", "idle"):
                    sample = report[name]
                    problems.extend(f"{name} {error}" for error in sample_failures(sample))
                    print(name, "missed callbacks by second", sample["missedPerSecond"], file=summary)
            except (TypeError, KeyError):
                problems.append("Incomplete display callback measurements in frame-probe.json.")
        for index in range(1, 4):
            empty = read_launch(out, f"empty-{index}", problems)
            paired = read_launch(out, f"paired-{index}", problems)
            if not empty or not paired:
                continue
            compare(summary, index, empty, paired)
            problems.extend(f"Start {index} {error}" for error in launch_failures(empty, paired))
        if problems:
            print(*problems, sep="\n", file=summary)
    if problems:
        sys.exit("\n".join(problems))
