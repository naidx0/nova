import XCTest
@testable import Nova

final class WorkPlacesTests: XCTestCase {
    @MainActor
    func testNewSessionUsesTheNumbersAndProjectIDsShownByTheDesk() async throws {
        var sent = [String]()
        let desk = PhoneDesk { sent.append($0); return UInt64(sent.count) }
        XCTAssertTrue(desk.press(.init(action: .new)))
        try desk.apply(Data(#"""
        {"ack":1,"paired":true,"pairing":false,"view":{"current":"fresh","model":["Small","Low"],
          "places":{"computer":"Studio","deviceSign":"studio","project":"Port","computers":[[5,"Studio","Here",null],[7,"Other","Away",100]],
          "projects":[{"id":"west","name":"Port","computer":"Studio"},{"id":"east","name":"Port","computer":"Other","deviceSign":"server"}]}}}
        """#.utf8))
        XCTAssertTrue(desk.reading)
        let places = try XCTUnwrap(desk.places)
        XCTAssertEqual(places.deviceSign, "studio")
        XCTAssertEqual(places.projects[1].deviceSign, "server")
        XCTAssertEqual(places.computers.map(\.n), [5, 7])
        XCTAssertTrue(desk.press(places.computers[1].select(thread: "fresh")))
        let command = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(sent[1].utf8)) as? [String:Any])
        XCTAssertEqual(command["action"] as? String, "computer")
        XCTAssertEqual(command["name"] as? String, "Other")
        XCTAssertEqual(command["n"] as? Int, 7)
        try desk.apply(Data(#"{"ack":2,"paired":true,"pairing":false,"view":{}}"#.utf8))
        XCTAssertTrue(desk.press(places.projects[1].select(thread: "fresh")))
        XCTAssertEqual(try JSONSerialization.jsonObject(with: Data(sent[2].utf8)) as? [String:String],
                       ["action":"project","thread":"fresh","project":"east"])
        try desk.apply(Data(#"{"ack":3,"paired":true,"pairing":false,"view":{"places":null}}"#.utf8))
        XCTAssertNil(desk.places)
    }

    @MainActor
    func testProviderExpansionAndChoiceKeepTheOriginalName() async throws {
        let desk = PhoneDesk { _ in 1 }
        try desk.apply(Data(#"""
        {"ack":0,"paired":true,"pairing":false,"view":{"current":"fresh","asksWho":true,
          "choosing":{"asks":"Who answers?","rows":[{"head":"Studio"},{"more":"Agent","group":3,"open":true},
            {"title":"Small","n":6,"name":"Agent Small","on":true}],"efforts":["Low","High"],"effort":0}}}
        """#.utf8))
        XCTAssertTrue(desk.asksWho)
        let chooser = try XCTUnwrap(desk.choosing)
        let group = try XCTUnwrap(chooser.rows[1].select(thread: "fresh"))
        XCTAssertEqual(group.action.rawValue, "older_models")
        XCTAssertEqual(group.group, 3)
        let model = try XCTUnwrap(chooser.rows[2].select(thread: "fresh"))
        XCTAssertEqual(model.action.rawValue, "model")
        XCTAssertEqual(model.name, "Agent Small")
        XCTAssertEqual(model.n, 6)
    }
}
