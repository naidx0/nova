import XCTest
@testable import Nova

final class PictureTests: XCTestCase {
    @MainActor
    func testPhotoCanBeSentWithoutACaption() async throws {
        var sent = [String]()
        let desk = PhoneDesk { sent.append($0); return UInt64(sent.count) }
        try desk.apply(Data(#"{"ack":0,"paired":true,"pairing":false,"view":{"current":"a","attachments":["card.jpg"]}}"#.utf8))
        desk.send()
        XCTAssertEqual(sent.count, 1)
    }
    @MainActor
    func testImageCannotCrossSessionsOrInterruptAnEdit() async throws {
        var serial: UInt64 = 0
        let desk = PhoneDesk { _ in serial += 1; return serial }
        try desk.apply(Data(#"{"ack":0,"paired":true,"pairing":false,"view":{"current":"a","attachments":["card.jpg"],"uploading":[]}}"#.utf8))
        XCTAssertEqual(desk.attachments, ["card.jpg"])
        var received: [String] = []
        let number = try XCTUnwrap(desk.pictures.request(row: "1", file: "chart", desk: desk) { reply in
            if let reply { received.append(reply.row) }
        })
        desk.edit("still typing")
        XCTAssertEqual(desk.text, "still typing")
        desk.pictures.deliver(.init(thread: "a", row: "2", file: "chart", request: number, picture: nil, says: nil))
        XCTAssertTrue(received.isEmpty)
        try desk.apply(Data(#"{"ack":2,"paired":true,"pairing":false,"view":{"current":"b","attachments":[],"draft":""}}"#.utf8))
        desk.pictures.deliver(.init(thread: "a", row: "1", file: "chart", request: number, picture: nil, says: nil))
        XCTAssertTrue(received.isEmpty)
        XCTAssertTrue(desk.attachments.isEmpty)
    }
}
