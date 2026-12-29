import XCTest
@testable import Nova

final class ActivityTests: XCTestCase {
    func testWorkingActivityIdentifiesTheComputerWithoutAStep() throws {
        let json = #"{"id":"a","name":"Beacon","computer":"Studio","state":"working"}"#
        let session = try JSONDecoder().decode(Session.self, from: Data(json.utf8))
        XCTAssertEqual(session.activityTitle, "Studio, Beacon")
        XCTAssertEqual(session.activityStep, "Working")
    }

    @MainActor
    func testActivityAnswerCannotRepeatOrChangeQuestions() async throws {
        var commands = [String]()
        let desk = PhoneDesk { commands.append($0); return UInt64(commands.count) }
        func apply(_ ask: String, _ reach: String = "Here") throws {
            let frame = #"{"ack":0,"paired":true,"pairing":false,"view":{"threads":[{"id":"a","name":"Beacon","state":"asks","reach":"\#(reach)"}],"needs":[{"thread":"a","row":{"id":"r","ask":"\#(ask)","wants":"cargo test","choices":["Allow","Do not allow"]}}]}}"#
            try desk.apply(Data(frame.utf8))
        }
        try apply("one")
        let first = try XCTUnwrap(ActivityDecision(desk))
        try apply("two")
        XCTAssertFalse(first.submit(on: desk, allow: true))
        try apply("two", "Away")
        XCTAssertNil(ActivityDecision(desk))
        try apply("two")
        let second = try XCTUnwrap(ActivityDecision(desk))
        XCTAssertTrue(second.submit(on: desk, allow: false))
        XCTAssertFalse(second.submit(on: desk, allow: true))
        XCTAssertEqual(commands.count, 1)
        let sent = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(commands[0].utf8)) as? NSDictionary)
        XCTAssertEqual(sent["ask"] as? String, "two")
        XCTAssertEqual(sent["picks"] as? [Int], [1])
    }
}
