import Observation
import XCTest
@testable import Nova

final class QuestionTests: XCTestCase {
    @MainActor
    private final class TargetObserver {
        private(set) var changed = false

        init(_ desk: PhoneDesk) {
            withObservationTracking {
                _ = ComposerTarget(desk)
            } onChange: {
                MainActor.assumeIsolated { self.changed = true }
            }
        }
    }

    @MainActor
    func testComposerObservesQuestionChangesButNotStreamingWords() async throws {
        let desk = PhoneDesk { _ in nil }
        func splice(_ from: Int, _ gone: Int, _ rows: String) throws {
            try desk.apply(Data(#"""
            {"ack":1,"paired":true,"pairing":false,"view":{"rows":{"from":\#(from),"gone":\#(gone),"fresh":[\#(rows)]}}}
            """#.utf8))
        }
        try desk.apply(Data(#"{"ack":1,"paired":true,"pairing":false,"view":{"current":"one"}}"#.utf8))
        let idle = TargetObserver(desk)
        try splice(0, 0, #"{"id":"s","live":true,"text":"One"}"#)
        try splice(0, 1, #"{"id":"s","live":true,"text":"One two"}"#)
        XCTAssertFalse(idle.changed)
        try splice(1, 0, #"{"id":"a","ask":"time","text":"When?","own":"A time"}"#)
        XCTAssertTrue(idle.changed)
        XCTAssertEqual(ComposerTarget(desk).ask, "time")
        let waiting = TargetObserver(desk)
        try splice(0, 1, #"{"id":"s","live":false,"text":"One two three"}"#)
        try splice(2, 0, #"{"id":"b","ask":"gate","text":"Which gate?"}"#)
        XCTAssertFalse(waiting.changed)
        try splice(1, 1, #"{"id":"a","ask":"time","text":"When?","own":"Departure time"}"#)
        XCTAssertTrue(waiting.changed)
        XCTAssertEqual(ComposerTarget(desk).placeholder, "Departure time")
        try splice(1, 1, "")
        XCTAssertEqual(ComposerTarget(desk).ask, "gate")
        try desk.apply(Data(#"""
        {"ack":1,"paired":true,"pairing":false,"full":true,"view":{"rows":{"from":0,"gone":0,"fresh":[]}}}
        """#.utf8))
        XCTAssertNil(ComposerTarget(desk).ask)
    }

    private let home = Data(#"""
    {"ack":0,"paired":true,"pairing":false,"view":{"needs":[
      {"thread":"one","row":{"id":"time","ask":"time","text":"When?"}},
      {"thread":"one","row":{"id":"gate","ask":"gate","text":"Which gate?","own":"Type a gate"}}
    ]}}
    """#.utf8)

    private func opened(draft: String = "") -> Data {
        Data(#"""
        {"ack":1,"paired":true,"pairing":false,"view":{"current":"one","draft":"\#(draft)","rows":{"from":0,"gone":0,"fresh":[
          {"id":"r1","ask":"time","text":"When?"},
          {"id":"r2","ask":"gate","text":"Which gate?","own":"Type a gate"}
        ]}}}
        """#.utf8)
    }

    @MainActor
    func testReturningToTheComposerKeepsTheTappedQuestionThroughEditAcknowledgements() async throws {
        var sent = [String]()
        let desk = PhoneDesk { sent.append($0); return UInt64(sent.count) }
        try desk.apply(home)
        desk.open("one", answering: "gate")
        try desk.apply(opened())
        XCTAssertNil(desk.composing)
        desk.edit("N")
        XCTAssertTrue(desk.composing?.answers(thread: "one", ask: "gate") == true)
        XCTAssertFalse(desk.composing?.answers(thread: "one", ask: "time") == true)
        XCTAssertFalse(desk.composing?.answers(thread: "two", ask: "gate") == true)
        desk.edit("North")
        XCTAssertEqual(ComposerTarget(desk).ask, "gate")
        try desk.apply(Data(#"{"ack":2,"paired":true,"pairing":false,"view":{"draft":"N"}}"#.utf8))
        try desk.apply(Data(#"{"ack":3,"paired":true,"pairing":false,"view":{"draft":"North"}}"#.utf8))
        let resumed = ComposerTarget(desk)
        XCTAssertEqual(resumed.prompt, "Which gate?")
        XCTAssertEqual(resumed.placeholder, "Type a gate")
        resumed.send(on: desk)
        let command = try XCTUnwrap(JSONSerialization.jsonObject(with: Data((sent.last ?? "").utf8)) as? [String:String])
        XCTAssertEqual(command, ["action":"send", "thread":"one", "ask":"gate", "text":"North"])
    }

    @MainActor
    func testErasingAStaleReplyReleasesTheCardAfterResuming() async throws {
        var sent = [String]()
        let desk = PhoneDesk { sent.append($0); return UInt64(sent.count) }
        try desk.apply(home)
        desk.open("one", answering: "gate")
        try desk.apply(opened())
        desk.edit("North")
        try desk.apply(Data(#"""
        {"ack":2,"paired":true,"pairing":false,"view":{"draft":"North",
         "needs":[{"thread":"one","row":{"id":"time","ask":"time","text":"When?"}}],
         "rows":{"from":1,"gone":1,"fresh":[]}}}
        """#.utf8))
        let resumed = ComposerTarget(desk)
        XCTAssertEqual(resumed.ask, "gate")
        resumed.send(on: desk)
        XCTAssertEqual(sent.count, 2)
        XCTAssertEqual(desk.text, "North")
        XCTAssertNotNil(desk.note)
        desk.edit("")
        XCTAssertNil(desk.answerCard)
        XCTAssertEqual(ComposerTarget(desk).ask, "time")
        desk.edit("Noon")
        XCTAssertEqual(ComposerTarget(desk).ask, "time")
    }

    @MainActor
    func testClosedCardBeforeTheFirstKeystrokeDoesNotTrapTheComposer() async throws {
        let desk = PhoneDesk { _ in 1 }
        try desk.apply(home)
        desk.open("one", answering: "gate")
        try desk.apply(opened())
        try desk.apply(Data(#"""
        {"ack":1,"paired":true,"pairing":false,"view":{
         "needs":[{"thread":"one","row":{"id":"time","ask":"time","text":"When?"}}],
         "rows":{"from":1,"gone":1,"fresh":[]}}}
        """#.utf8))
        XCTAssertNil(desk.answerCard)
        XCTAssertEqual(ComposerTarget(desk).ask, "time")
    }

    @MainActor
    func testReplacementDraftAndDifferentThreadDoNotInheritAnAddress() async throws {
        let desk = PhoneDesk { _ in 1 }
        try desk.apply(home)
        try desk.apply(opened())
        desk.open("one", answering: "gate")
        desk.edit("North")
        XCTAssertEqual(ComposerTarget(desk).ask, "gate")
        try desk.apply(Data(#"{"ack":1,"paired":true,"pairing":false,"view":{"draft":"North"}}"#.utf8))
        try desk.apply(Data(#"{"ack":1,"paired":true,"pairing":false,"view":{"draft":"Other words"}}"#.utf8))
        XCTAssertNil(ComposerTarget(desk).ask)
        XCTAssertEqual(desk.text, "Other words")
        desk.edit("")
        desk.edit("Again")
        XCTAssertNotNil(ComposerTarget(desk).ask)
        try desk.apply(Data(#"{"ack":2,"paired":true,"pairing":false,"view":{"current":"two","draft":"Again"}}"#.utf8))
        XCTAssertEqual(ComposerTarget(desk).thread, "two")
        XCTAssertNil(ComposerTarget(desk).ask)
    }

    @MainActor
    func testWriteAnAnswerKeepsTheSecondCardAcrossOpenAndEdit() async throws {
        var sent = [String]()
        let desk = PhoneDesk { sent.append($0); return UInt64(sent.count) }
        try desk.apply(home)
        desk.open("one", answering: "gate")
        try desk.apply(opened())
        let address = ComposerTarget(desk)
        XCTAssertEqual(address.ask, "gate")
        XCTAssertEqual(address.prompt, "Which gate?")
        XCTAssertEqual(address.placeholder, "Type a gate")
        desk.edit("North")
        address.send(on: desk)
        try desk.apply(Data(#"{"ack":2,"paired":true,"pairing":false,"view":{"draft":"North"}}"#.utf8))
        let command = try XCTUnwrap(JSONSerialization.jsonObject(with: Data((sent.last ?? "").utf8)) as? [String:String])
        XCTAssertEqual(command, ["action":"send", "thread":"one", "ask":"gate", "text":"North"])
        try desk.apply(Data(#"""
        {"ack":3,"paired":true,"pairing":false,"view":{"draft":"","needs":[],"rows":{"from":1,"gone":1,"fresh":[]}}}
        """#.utf8))
        XCTAssertEqual(ComposerTarget(desk).ask, "time")
    }

    @MainActor
    func testClosedCardCannotRedirectTypedWordsToTheFirstQuestion() async throws {
        var sent = [String]()
        let desk = PhoneDesk { sent.append($0); return UInt64(sent.count) }
        try desk.apply(home)
        try desk.apply(opened())
        desk.open("one", answering: "gate")
        let address = ComposerTarget(desk)
        XCTAssertEqual(address.ask, "gate")
        desk.edit("North")
        try desk.apply(Data(#"""
        {"ack":2,"paired":true,"pairing":false,"view":{"draft":"North","needs":[],"rows":{"from":1,"gone":1,"fresh":[]}}}
        """#.utf8))
        address.send(on: desk)
        XCTAssertEqual(sent.count, 1)
        XCTAssertEqual(desk.text, "North")
        XCTAssertNotNil(desk.note)
    }

    @MainActor
    func testHomeReplyNeverAdoptsAnExistingDraftOrReopensAStaleCard() async throws {
        let desk = PhoneDesk { _ in 1 }
        try desk.apply(home)
        desk.open("one", answering: "gate")
        try desk.apply(opened(draft: "Already here"))
        XCTAssertEqual(desk.text, "Already here")
        XCTAssertNil(ComposerTarget(desk).ask)
        desk.showChats()
        desk.open("one", answering: "missing")
        XCTAssertFalse(desk.reading)
        XCTAssertNotNil(desk.note)
    }

    @MainActor
    func testCardClosedWhileOpeningNeverShowsAnUnrelatedQuestion() async throws {
        let desk = PhoneDesk { _ in 1 }
        try desk.apply(home)
        desk.open("one", answering: "gate")
        try desk.apply(Data(#"""
        {"ack":1,"paired":true,"pairing":false,"view":{"current":"one","needs":[],
         "rows":{"from":0,"gone":0,"fresh":[{"id":"r1","ask":"time","text":"When?"}]}}}
        """#.utf8))
        XCTAssertFalse(desk.reading)
        XCTAssertNotNil(desk.note)
        desk.open("one")
        XCTAssertTrue(desk.reading)
        XCTAssertEqual(ComposerTarget(desk).ask, "time")
    }

    @MainActor
    func testFreeAnswerKeepsTheQuestionAtThePressEvenIfItClosesBeforeEditAck() async throws {
        var sent = [String]()
        let desk = PhoneDesk { sent.append($0); return UInt64(sent.count) }
        try desk.apply(Data(#"""
        {"ack":0,"paired":true,"pairing":false,"view":{"current":"one","rows":{"from":0,"gone":0,"fresh":[
          {"id":"past","asked":"When?","answer":"Now"},
          {"id":"here","ask":"which","text":"Which?","choices":[],"own":"Your own words"}
        ]}}}
        """#.utf8))
        let address = ComposerTarget(desk)
        desk.edit("This one")
        address.send(on: desk)
        try desk.apply(Data(#"""
        {"ack":1,"paired":true,"pairing":false,"view":{"draft":"This one","rows":{"from":1,"gone":1,"fresh":[
          {"id":"later","ask":"next","text":"Continue?","choices":["Yes","No"]}
        ]}}}
        """#.utf8))
        XCTAssertEqual(sent.count, 2)
        let command = try XCTUnwrap(JSONSerialization.jsonObject(with: Data((sent.last ?? "").utf8)) as? [String:String])
        XCTAssertEqual(command, ["action":"send", "thread":"one", "ask":"which", "text":"This one"])
    }

    @MainActor
    func testAQuestionDoesNotTakeOverExistingWords() async throws {
        let desk = PhoneDesk { _ in nil }
        try desk.apply(Data(#"""
        {"ack":0,"paired":true,"pairing":false,"view":{"current":"one","draft":"Already here","rows":{"from":0,"gone":0,"fresh":[
          {"id":"later","ask":"next","text":"Continue?","choices":["Yes","No"]}
        ]}}}
        """#.utf8))
        XCTAssertNil(ComposerTarget(desk).ask)
    }
}
