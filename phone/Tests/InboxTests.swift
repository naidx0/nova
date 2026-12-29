import XCTest
@testable import Nova

final class InboxTests: XCTestCase {
    private let sample = #"""
    {"count":[2,0,0,0],"rows":[
        {"at":"one","seen":"before","what":"The tide","card":{
            "title":"The tide","from":"Studio","came":"","busy":false,"why":["","High"," water"],
            "speaks":[],"shows":{"words":"Is the gate open?","answer":["Draft","Yes."]},
            "buttons":[{"n":1,"words":"Reply","writes":["Yes.","Send"]},
                       {"n":2,"words":"Remove","final":true}]}},
        {"at":"two","seen":"notice","notice":{"who":"Studio","what":"Ready","more":"","place":"",
         "sign":"asks","runs":false,"answers":[{"n":0,"words":"Clear","at":"talk 7","seen":"original"},
                                              {"words":"Open","turns":true}]}},
        {"at":"just 9","just":9,"title":"The tide","chose":"Cleared","undo":true},
        {"at":"later","kind":"Later","count":3}
    ]}
    """#

    func testReplyAndConfirmationUseTheRevisionThatWasRead() throws {
        let state = try JSONDecoder().decode(InboxState.self, from: Data(sample.utf8))
        let row = try XCTUnwrap(state.rows.first)
        XCTAssertEqual(row.card?.shows?.answer, ["Draft", "Yes."])
        let reply = try XCTUnwrap(row.actions.first)
        XCTAssertNil(reply.command(in: row))
        let sent = try XCTUnwrap(reply.command(in: row, text: "Yes, until noon."))
        let data = try JSONEncoder().encode(sent)
        let actual = try JSONSerialization.jsonObject(with: data) as? NSDictionary
        XCTAssertEqual(actual, ["action":"reply", "at":"one", "seen":"before", "button":1, "text":"Yes, until noon."])
        let remove = try XCTUnwrap(row.actions.last)
        XCTAssertNil(remove.command(in: row)?.sure)
        XCTAssertEqual(remove.command(in: row, confirmed: true)?.sure, true)
    }

    func testNoticeActionCanAddressTheUnderlyingTalk() throws {
        let state = try JSONDecoder().decode(InboxState.self, from: Data(sample.utf8))
        let row = try XCTUnwrap(state.rows.first { $0.at == "two" })
        let command = try XCTUnwrap(row.actions.first?.command(in: row))
        XCTAssertEqual(command.at, "talk 7")
        XCTAssertEqual(command.seen, "original")
        XCTAssertEqual(command.button, 0)
        XCTAssertEqual(row.actions.last?.command(in: row)?.action, .turn)
        XCTAssertEqual(state.rows.compactMap(\.just), [9])
        XCTAssertEqual(state.rows.last?.kind, "Later")
    }
}
