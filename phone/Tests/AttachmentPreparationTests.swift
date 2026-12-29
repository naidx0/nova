import XCTest
@testable import Nova

final class AttachmentPreparationTests: XCTestCase {
    @MainActor
    func testAttachedFileKeepsItsComputerAndProjectUntilRemoved() async throws {
        var sent = [String]()
        let desk = PhoneDesk { sent.append($0); return UInt64(sent.count) }
        try desk.apply(Data(#"""
        {"ack":0,"paired":true,"pairing":false,"view":{"current":"a","attachments":["map.jpg"],"uploading":[]}}
        """#.utf8))
        XCTAssertTrue(desk.destinationLocked)
        XCTAssertFalse(desk.press(.init(action: .project, thread: "a", project: "other")))
        XCTAssertFalse(desk.press(.init(action: .computer, thread: "a", name: "Laptop", n: 1)))
        XCTAssertTrue(sent.isEmpty)
        XCTAssertTrue(desk.press(.init(action: .models, thread: "a")))
        try desk.apply(Data(#"{"ack":1,"paired":true,"pairing":false,"view":{"attachments":[]}}"#.utf8))
        XCTAssertFalse(desk.destinationLocked)
        XCTAssertTrue(desk.press(.init(action: .project, thread: "a", project: "other")))
    }

    @MainActor
    func testTargetedAnswerCannotAcceptFilesOrLeaveOneForAnotherTurn() async throws {
        for kind in [DeskCommand.Action.file, .photo] {
            var sent = [String]()
            let desk = PhoneDesk { sent.append($0); return UInt64(sent.count) }
            try desk.apply(Data(#"""
            {"ack":0,"paired":true,"pairing":false,"view":{"current":"a",
             "rows":{"from":0,"gone":0,"fresh":[{"id":"q","ask":"gate","text":"Which gate?"}]}}}
            """#.utf8))
            XCTAssertFalse(desk.press(.init(action: kind, thread: "a")))
            XCTAssertTrue(sent.isEmpty)
        }
        for files in [#""attachments":["map.jpg"]"#, #""uploading":["map.jpg"]"#] {
            var sent = [String]()
            let desk = PhoneDesk { sent.append($0); return UInt64(sent.count) }
            try desk.apply(Data(#"""
            {"ack":0,"paired":true,"pairing":false,"view":{"current":"a",\#(files),
             "rows":{"from":0,"gone":0,"fresh":[{"id":"q","ask":"gate","text":"Which gate?"}]}}}
            """#.utf8))
            desk.edit("North")
            ComposerTarget(desk).send(on: desk)
            try desk.apply(Data(#"{"ack":1,"paired":true,"pairing":false,"view":{"draft":"North"}}"#.utf8))
            XCTAssertEqual(sent.count, 1)
            XCTAssertEqual(desk.text, "North")
            try desk.apply(Data(#"{"ack":1,"paired":true,"pairing":false,"view":{"attachments":[],"uploading":[]}}"#.utf8))
            ComposerTarget(desk).send(on: desk)
            XCTAssertEqual(sent.count, 2)
        }
    }

    @MainActor
    func testPreparationLocksDestinationAndRejectsAStalePickerEvenAfterReturning() async throws {
        var sent = [String]()
        let desk = PhoneDesk { sent.append($0); return UInt64(sent.count) }
        try desk.apply(Data(#"""
        {"ack":0,"paired":true,"pairing":false,"view":{"current":"a","model":["Large","High"],
         "places":{"computer":"Studio","project":"Port","computers":[],"projects":[]}}}
        """#.utf8))
        let first = try XCTUnwrap(desk.attachmentDestination)
        let file = AttachmentSource.file(URL(fileURLWithPath: "/map.jpg"))
        desk.prepare(file, at: first)
        let old = try XCTUnwrap(desk.preparation.pending)
        XCTAssertTrue(desk.destinationLocked)
        for action in [DeskCommand.Action.computer, .project, .model, .models, .effort] {
            XCTAssertFalse(desk.press(.init(action: action, thread: "a")))
        }
        XCTAssertTrue(sent.isEmpty)
        try desk.apply(Data(#"""
        {"ack":0,"paired":true,"pairing":false,"view":{
         "places":{"computer":"Laptop","project":"Port","computers":[],"projects":[]}}}
        """#.utf8))
        XCTAssertFalse(desk.preparation.accepts(old, current: "a"))
        XCTAssertFalse(desk.destinationLocked)
        try desk.apply(Data(#"""
        {"ack":0,"paired":true,"pairing":false,"view":{
         "places":{"computer":"Studio","project":"Port","computers":[],"projects":[]}}}
        """#.utf8))
        desk.prepare(file, at: first)
        XCTAssertFalse(desk.preparation.busy)
        desk.prepare(file, at: desk.attachmentDestination)
        XCTAssertTrue(desk.preparation.busy)
        try desk.apply(Data(#"{"ack":0,"paired":true,"pairing":false,"view":{"model":["Small","Low"]}}"#.utf8))
        XCTAssertFalse(desk.preparation.busy)
        XCTAssertTrue(desk.press(.init(action: .models, thread: "a")))
    }

    @MainActor
    func testQueuedPhotoDoesNotFollowAModelChangeBehindAnEdit() async throws {
        var sent = [String]()
        let desk = PhoneDesk { sent.append($0); return UInt64(sent.count) }
        try desk.apply(Data(#"{"ack":0,"paired":true,"pairing":false,"view":{"current":"a","model":["Large","High"]}}"#.utf8))
        desk.edit("Map")
        XCTAssertTrue(desk.press(.init(action: .photo, thread: "a")))
        try desk.apply(Data(#"{"ack":1,"paired":true,"pairing":false,"view":{"model":["Small","Low"],"draft":"Map"}}"#.utf8))
        XCTAssertEqual(sent.count, 1)
        XCTAssertEqual(desk.text, "Map")
    }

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
