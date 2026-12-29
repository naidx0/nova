import XCTest
@testable import Nova

final class FeedbackTests: XCTestCase {
    @MainActor
    func testScrollbackAndEditingStaySilent() async throws {
        var serial: UInt64 = 0
        let desk = PhoneDesk { _ in serial += 1; return serial }
        func update(_ view: String) throws {
            try desk.apply(Data(#"{"ack":\#(serial),"paired":true,"pairing":false,"view":\#(view)}"#.utf8))
        }
        try update(#"{"current":"work","draft":"Ready","rows":{"from":0,"gone":0,"fresh":[{"id":"1","md":true,"live":false}]}}"#)
        desk.showInbox()
        desk.open("work")
        desk.edit("")
        try update(#"{"draft":""}"#)
        try update(#"{"rows":{"from":0,"gone":0,"fresh":[{"id":"0","by":"you"}]}}"#)
        XCTAssertEqual(desk.sentFeedback, 0)
        XCTAssertEqual(desk.doneFeedback, 0)
        desk.edit("Go")
        desk.send()
        try update(#"{"draft":"Go"}"#)
        try update(#"{"draft":"","rows":{"from":2,"gone":0,"fresh":[{"id":"2","by":"you"},{"id":"3","md":true,"live":true}]}}"#)
        XCTAssertEqual(desk.sentFeedback, 1)
        XCTAssertEqual(desk.doneFeedback, 0)
        try update(#"{"rows":{"from":3,"gone":1,"fresh":[{"id":"3","md":true,"live":false}]}}"#)
        XCTAssertEqual(desk.doneFeedback, 1)
        try update(#"{"rows":{"from":3,"gone":1,"fresh":[{"id":"3","md":true,"live":false}]}}"#)
        XCTAssertEqual(desk.doneFeedback, 1)
    }
}

extension FeedbackTests {
    @MainActor
    func testDockStaysOnTheChosenSectionAfterClosingAChat() async throws {
        let desk = PhoneDesk { _ in nil }
        try desk.apply(Data(#"{"ack":0,"paired":true,"pairing":false,"view":{"current":"a"}}"#.utf8))
        XCTAssertEqual(desk.section, .chats)
        desk.showInbox()
        XCTAssertTrue(desk.path.isEmpty)
        desk.open("a")
        XCTAssertEqual(desk.path, [.talk])
        desk.path.removeLast()
        XCTAssertEqual(desk.section, .inbox)
        desk.section = .usage
        XCTAssertFalse(desk.reading)
        desk.showChats()
        XCTAssertEqual(desk.section, .chats)
    }
}
