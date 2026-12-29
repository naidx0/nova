import XCTest
@testable import Nova

final class ActivityTests: XCTestCase {
    @MainActor
    func testMachineSymbolUsesTheHostReportEvenForDuplicateNames() async throws {
        let desk = PhoneDesk { _ in nil }
        try desk.apply(Data(#"""
        {"ack":0,"paired":true,"pairing":false,"view":{
            "computers":[{"n":0,"name":"A","laptop":false,"words":"","reach":"Here"},
                         {"n":1,"name":"A","laptop":true,"words":"","reach":"Here"}],
            "threads":[{"id":"1","name":"B","computer":"A","laptop":true,"state":"working"}],
            "limits":[{"provider":"Demo","computer":"A","laptop":false,"name":"Week","percent":4,"until":""}]
        }}
        """#.utf8))
        XCTAssertEqual(desk.computers.map { Computer.symbol(laptop: $0.laptop) }, ["desktopcomputer", "laptopcomputer"])
        XCTAssertEqual(Computer.symbol(laptop: desk.threads[0].laptop), "laptopcomputer")
        XCTAssertEqual(Computer.symbol(laptop: desk.limits[0].laptop), "desktopcomputer")
    }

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
