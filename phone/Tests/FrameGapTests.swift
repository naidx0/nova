#if DEBUG
import XCTest
@testable import Nova

final class FrameGapTests: XCTestCase {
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
