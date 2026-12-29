#if DEBUG || (NOVA_WALK && targetEnvironment(simulator))
import XCTest
@testable import Nova

final class FrameGapTests: XCTestCase {
    func testClosingAnUnchangedLineDoesNotRequireAnotherBodyEvaluation() {
        var blocks = StreamBlockCounts()
        blocks.receive(["A"])
        blocks.render(0)
        blocks.receive(["A", "B"])
        XCTAssertEqual(blocks.seen, 1)
        XCTAssertEqual(blocks.redraws, 0)
        blocks.render(1)
        blocks.receive(["A", "B grows", "C"])
        XCTAssertEqual(blocks.seen, 1)
        blocks.render(1)
        XCTAssertEqual(blocks.seen, 2)
        XCTAssertEqual(blocks.redraws, 0)
        blocks.render(2)
        blocks.receive(["A", "B grows", "C", "End"], finished: true)
        XCTAssertEqual(blocks.seen, 3)
        blocks.render(3)
        blocks.render(2)
        XCTAssertEqual(blocks.seen, 4)
        XCTAssertEqual(blocks.redraws, 1)
        XCTAssertEqual(blocks.finishBodies, 2)
        XCTAssertEqual(blocks.finishRedraws, 1)
    }

    func testFinalRenderAloneCannotProveThatAStreamWasVisible() {
        var blocks = StreamBlockCounts()
        blocks.receive(["A", "B"])
        blocks.receive(["A", "B"], finished: true)
        blocks.render(0)
        XCTAssertEqual(blocks.seen, 1)
        XCTAssertEqual(blocks.closedDuringStream, 0)
    }

    func testEachRecordedWidgetIntervalIsInTheGapBreakdown() {
        var gaps = FrameGaps()
        gaps.tick(at: 0, next: 0.01)
        gaps.record(.glance, from: 0.014, to: 0.022)
        gaps.tick(at: 0.04, next: 0.05)
        XCTAssertEqual(gaps.longestGapWorkMS["glance"] ?? 0, 8, accuracy: 0.001)
    }

    func testInputWindowsCaptureTheFirstGapAndExcludeIdleTime() {
        var transitions = InteractionFrames()
        transitions.begin(at: 1.01, prior: (1.0, 1.01))
        transitions.tick(at: 1.06, next: 1.07)
        transitions.tick(at: 1.08, next: 1.09)
        transitions.tick(at: 2.02, next: 2.03)
        transitions.tick(at: 8.0, next: 8.01)
        XCTAssertEqual(transitions.longestGapMS, 940, accuracy: 0.001)
        XCTAssertEqual(transitions.samples, 1)
        XCTAssertEqual(transitions.frames, 3)
        transitions.begin(at: 8.01, prior: (8, 8.01))
        transitions.tick(at: 8.02, next: 8.03)
        XCTAssertEqual(transitions.samples, 2)
        XCTAssertEqual(transitions.frames, 4)
        XCTAssertEqual(transitions.longestGapMS, 940, accuracy: 0.001)
    }

    func testScrollCountsGestureStartWorkWithoutIdleTimeBetweenSwipes() {
        var sample = ScrollFrames()
        sample.start(display: 0, cpu: 0)
        sample.tick(display: 0.06, cpu: 11_000_000)
        sample.pause()
        sample.start(display: 5, cpu: 300_000_000)
        sample.tick(display: 5.02, cpu: 302_000_000)
        XCTAssertEqual(sample.count, 2)
        XCTAssertEqual(sample.workP95, 11)
        XCTAssertEqual(sample.maxInterval, 60, accuracy: 0.001)
    }

    func testScrollPercentileUsesThreadWorkAndReportsCadenceSeparately() {
        var sample = ScrollFrames()
        sample.tick(display: 0, cpu: 0)
        var cpu: UInt64 = 0
        for frame in 1...20 {
            cpu += frame == 7 ? 13_000_000 : 4_000_000
            sample.tick(display: Double(frame) / 60, cpu: cpu)
        }
        XCTAssertEqual(sample.count, 20)
        XCTAssertEqual(sample.workP95, 4)
        XCTAssertEqual(sample.intervalP95, 1000 / 60, accuracy: 0.01)
        sample.tick(display: 0.4, cpu: cpu + 8_000_000)
        XCTAssertEqual(sample.workP95, 8)
        XCTAssertEqual(sample.maxInterval, 1000 / 15, accuracy: 0.01)
    }

    func testStreamCountsSpacesAndUnicodeWithoutSplittingEveryWord() {
        let texts = ["", "  ", "A\r\n\tB", " cafe\u{301} \u{a0}🌱　Hello", "  1  2\n3   ",
                     String(repeating: "one two three four five\n\n", count: 2000)]
        for text in texts {
            XCTAssertEqual(FrameGaps.wordCount(text), text.split(whereSeparator: { $0.isWhitespace }).count)
        }
    }

    func testCadenceAndMissesFollowTheDisplayLink() {
        for frequency in [60.0, 120.0] {
            let period = 1 / frequency
            var gaps = FrameGaps()
            gaps.tick(at: 1, next: 1 + period)
            XCTAssertEqual(gaps.frames, 0)
            gaps.tick(at: 1 + period, next: 1 + 2 * period)
            XCTAssertEqual(gaps.missed, 0)
            gaps.tick(at: 1 + 5 * period, next: 1 + 6 * period)
            XCTAssertEqual(gaps.frames, 2)
            XCTAssertEqual(gaps.missed, 3)
            XCTAssertEqual(gaps.longestGapMS, 4_000 * period, accuracy: 0.001)
        }
    }

    func testMissesLandInTheirScheduledSecondIncludingAcrossBoundaries() {
        var stream = FrameGaps()
        stream.tick(at: 10, next: 10.25)
        stream.tick(at: 10.5, next: 10.75)
        stream.tick(at: 12.25, next: 12.5)
        // 0.25, 0.75, 1.00, 1.25, 1.50, 1.75, 2.00
        XCTAssertEqual(stream.missedPerSecond, [2, 4, 1])
        XCTAssertEqual(stream.missedPerSecond.reduce(0, +), stream.missed)
        XCTAssertEqual(stream.longestGapStartMS, 500)
        XCTAssertEqual(stream.longestGapMS, 1750)
    }

    func testCleanSecondsAreKeptAndLongerStreamsAreNotTruncated() {
        var stream = FrameGaps()
        for index in 0...64 {
            let time = 10 + Double(index) * 0.25
            stream.tick(at: time, next: time + 0.25)
        }
        XCTAssertEqual(stream.missedPerSecond, Array(repeating: 0, count: 16))
        stream.tick(at: 26.5, next: 26.75)
        XCTAssertEqual(stream.missed, 1)
        XCTAssertEqual(stream.missedPerSecond.last, 1)
    }

    func testLongestGapOverlapsOnlyMeasuredWorkInsideItsBounds() {
        var stream = FrameGaps()
        stream.tick(at: 10, next: 10.01)
        stream.record(.deskUpdate, from: 10.01, to: 10.05)
        stream.tick(at: 10.03, next: 10.04)
        stream.record(.readBlocks, from: 10.06, to: 10.12)
        stream.tick(at: 10.10, next: 10.11)
        XCTAssertEqual(stream.longestGapWorkMS["deskUpdate"] ?? -1, 20, accuracy: 0.001)
        XCTAssertEqual(stream.longestGapWorkMS["readBlocks"] ?? -1, 40, accuracy: 0.001)
        XCTAssertEqual(stream.longestGapUnattributedMS, 10, accuracy: 0.001)
    }

    func testNestedWorkKeepsTheOuterPrefixAndCountsEachMillisecondOnce() {
        var stream = FrameGaps()
        stream.tick(at: 0, next: 0.01)
        stream.record(.readBlocks, from: 0.02, to: 0.04)
        stream.record(.followTail, from: 0.01, to: 0.05)
        stream.tick(at: 0.06, next: 0.07)
        XCTAssertEqual(stream.longestGapWorkMS["readBlocks"] ?? -1, 20, accuracy: 0.001)
        XCTAssertEqual(stream.longestGapWorkMS["followTail"] ?? -1, 20, accuracy: 0.001)
        XCTAssertEqual(stream.longestGapUnattributedMS, 20, accuracy: 0.001)
    }

    func testControlDoesNotChangeStreamTotals() throws {
        var stream = FrameGaps()
        stream.tick(at: 10, next: 10.01)
        stream.tick(at: 10.01, next: 10.02)
        var control = FrameGaps()
        control.tick(at: 10.02, next: 10.03)
        control.tick(at: 10.22, next: 10.23)
        XCTAssertEqual(control.missed, 19)
        XCTAssertEqual(stream.missed, 0)
        let values = try XCTUnwrap(JSONSerialization.jsonObject(with: JSONEncoder().encode(control)) as? [String:Any])
        XCTAssertEqual(values["missed"] as? Int, 19)
        XCTAssertNil(values["previous"])
    }
}
#endif
