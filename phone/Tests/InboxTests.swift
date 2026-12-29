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

    func testQuestionUsesTheSameSessionHeaderInBothInboxStates() throws {
        let rows = try JSONDecoder().decode([InboxRow].self, from: Data(#"""
        [
            {"at":"group","kind":"Questions of agents","open":true},
            {"at":"one","questionThread":"harbour","seen":"v1","what":"May I run this?"},
            {"at":"one","questionThread":"harbour","seen":"v1","card":{
                "title":"May I run this?","from":"Harbour map in Harbour, on Studio","came":"",
                "busy":false,"why":[],"speaks":[],"buttons":[]}},
            {"at":"mail","kind":"Mail"}
        ]
        """#.utf8))
        XCTAssertEqual(rows.first?.groupTitle, "Needs you")
        XCTAssertEqual(rows.last?.groupTitle, "Mail")
        XCTAssertEqual(rows.compactMap(\.questionThread), ["harbour", "harbour"])
        XCTAssertEqual(rows[1].heading, rows[2].heading)
    }

    func testDenialIsShownBesideApprovalWithItsOriginalRevision() throws {
        let row = try JSONDecoder().decode(InboxRow.self, from: Data(#"""
        {"at":"ask","seen":"v4","card":{
            "title":"Beacon","from":"Studio","came":"","busy":false,"why":[],"speaks":[],
            "buttons":[{"n":2,"words":"Allow","main":true},
                       {"n":5,"words":"Do not allow","alternative":true},
                       {"n":6,"words":"Later","quiet":true}]}}
        """#.utf8))
        XCTAssertEqual(row.primary?.label, "Allow")
        XCTAssertEqual(row.alternative?.label, "Do not allow")
        XCTAssertEqual(row.alternative?.command(in: row)?.button, 5)
        XCTAssertEqual(row.alternative?.command(in: row)?.seen, "v4")
        XCTAssertEqual(row.secondary.map(\.label), ["Later"])
    }

    func testAllSingleChoiceAnswersStayVisibleAlongsideTheirNotes() throws {
        let row = try JSONDecoder().decode(InboxRow.self, from: Data(#"""
        {"at":"question","seen":"v7","notice":{"who":"Studio","what":"Which route first?",
          "more":"","place":"","sign":"asks","runs":false,"answers":[
            {"n":2,"words":"Fastest","option":true,"main":true},
            {"n":3,"words":"Fewest changes","option":true,"note":"One train"},
            {"n":5,"words":"Later","quiet":true}]}}
        """#.utf8))
        XCTAssertEqual(row.options.map(\.label), ["Fastest", "Fewest changes"])
        XCTAssertEqual(row.options.last?.note, "One train")
        XCTAssertEqual(row.options.last?.command(in: row)?.button, 3)
        XCTAssertEqual(row.secondary.map(\.label), ["Later"])
        XCTAssertNil(row.primary)
    }

    func testConversationOpensWhileLettersStillExpand() throws {
        let notice = try JSONDecoder().decode(InboxRow.self, from: Data(#"{"at":"talk 7-host","talk":"7-host","conversation":[{"id":5,"mine":false,"who":"Dock","text":"Tide?"}]}"#.utf8))
        let row = try JSONDecoder().decode(InboxState.self, from: Data(sample.utf8)).rows[0]
        XCTAssertEqual(notice.tap.action, .turn)
        XCTAssertNil(notice.tap.thread)
        XCTAssertEqual(notice.tap.at, "talk 7-host")
        XCTAssertEqual(notice.conversation?.first?.text, "Tide?")
        XCTAssertEqual(row.tap.action, .turn)
        XCTAssertEqual(row.tap.at, "one")
    }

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

    func testOnlyOneMainButtonAndClearKeepsTheOriginalAddress() throws {
        let row = try JSONDecoder().decode(InboxRow.self, from: Data(#"""
        {"at":"inbox 1","seen":"v3","card":{
            "title":"The beacon","from":"Studio","came":"","busy":false,"why":[],"speaks":[],
            "buttons":[{"n":5,"words":"Later","quiet":true},
                       {"n":8,"words":"Go on","main":true},
                       {"n":3,"words":"Take it off this list","final":true},
                       {"n":4,"words":"Open"}]}}
        """#.utf8))
        XCTAssertEqual(row.primary?.label, "Go on")
        XCTAssertEqual(row.secondary.map(\.label), ["Later", "Clear", "Open"])
        let clear = try XCTUnwrap(row.secondary.first { $0.label == "Clear" })
        XCTAssertEqual(clear.final, true)
        XCTAssertNil(clear.command(in: row)?.sure)
        let command = try XCTUnwrap(clear.command(in: row, confirmed: true))
        XCTAssertEqual(command.at, "inbox 1")
        XCTAssertEqual(command.seen, "v3")
        XCTAssertEqual(command.button, 3)
        XCTAssertEqual(command.sure, true)
    }

    func testMultipleChoicesStayVisibleAndOutOfTheMenu() throws {
        let row = try JSONDecoder().decode(InboxRow.self, from: Data(#"""
        {"at":"question","seen":"v4","notice":{
            "who":"Studio","what":"Which days?","more":"","place":"","sign":"asks","runs":false,
            "answers":[{"n":4,"words":"Sunday","ticked":false,"main":true},
                       {"n":3,"words":"Monday","ticked":true},
                       {"n":5,"words":"Later"}]}}
        """#.utf8))
        XCTAssertNil(row.primary)
        XCTAssertEqual(row.choices.map(\.ticked), [false,true])
        XCTAssertEqual(row.secondary.map(\.label), ["Later"])
        XCTAssertEqual(row.choices.first?.command(in: row)?.button, 4)
    }
}
