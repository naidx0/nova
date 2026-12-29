import XCTest
@testable import Nova

final class AttachmentPreparationTests: XCTestCase {
    func testCannotSendCaptionUntilPreparationFinishes() throws {
        var preparation = AttachmentPreparation<String>()
        XCTAssertFalse(preparation.busy)
        for source in ["file", "photo"] {
            preparation.begin(source, for: "a", current: "a")
            let job = try XCTUnwrap(preparation.pending)
            XCTAssertTrue(preparation.busy)
            preparation.begin("other", for: "a", current: "a")
            XCTAssertEqual(preparation.pending?.source, source)
            XCTAssertTrue(preparation.accepts(job, current: "a"))
            preparation.finish(job)
            XCTAssertFalse(preparation.busy)
        }
    }

    func testLatePickerAndCancelledTransferCannotAffectTheNextImport() throws {
        var preparation = AttachmentPreparation<String>()
        preparation.begin("photo", for: "a", current: "b")
        XCTAssertFalse(preparation.busy)
        preparation.begin("file", for: "a", current: "a")
        let old = try XCTUnwrap(preparation.pending)
        XCTAssertFalse(preparation.accepts(old, current: "b"))
        preparation.cancel()
        XCTAssertFalse(preparation.busy)
        preparation.begin("file", for: "a", current: "a")
        let next = try XCTUnwrap(preparation.pending)
        XCTAssertFalse(preparation.accepts(old, current: "a"))
        preparation.finish(old)
        XCTAssertTrue(preparation.busy)
        XCTAssertTrue(preparation.accepts(next, current: "a"))
    }
}
