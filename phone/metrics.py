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


if __name__ == "__main__":
    out = Path(sys.argv[1])
    problems = failures(json.loads((out / "frame-probe.json").read_text()))
    if problems:
        with (out / "summary.md").open("a") as summary:
            print(*problems, sep="\n", file=summary)
        sys.exit("\n".join(problems))
