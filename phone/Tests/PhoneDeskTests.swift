import XCTest
@testable import Nova

final class PhoneDeskTests: XCTestCase {
    @MainActor
    func testFullFrameDiscardsOldTailAfterCorruptDelta() async throws {
        let desk = PhoneDesk { _ in nil }
        try desk.apply(frame(#"{"rows":{"from":0,"gone":0,"fresh":[{"id":"old"}]}}"#))
        XCTAssertThrowsError(try desk.apply(frame(#"{"rows":{"from":3,"gone":0,"fresh":[]}}"#)))
        let full = #"{"ack":1,"paired":true,"pairing":false,"full":true,"view":{"rows":{"from":0,"gone":0,"fresh":[{"id":"new"}]}}}"#
        try desk.apply(Data(full.utf8))
        XCTAssertEqual(desk.rows.map(\.id), ["new"])
    }
    @MainActor
    func testOnlyTheChangedRowsMoveAndNullClearsASelection() async throws {
        let desk = PhoneDesk { _ in nil }
        try desk.apply(frame(#"""
        {"threads":[{"name":"Receipt","computer":"Studio","state":"working","id":"a"}],
         "current":"a","draft":"hello","rows":{"from":0,"gone":0,"fresh":[
           {"id":"1","by":"you","text":"How?"},
           {"id":"2","text":"By","live":true,"md":true},
           {"id":"3","note":"Done"}]}}
        """#))
        try desk.apply(frame(#"{"rows":{"from":1,"gone":1,"fresh":[{"id":"2","text":"By train."}]}}"#))
        XCTAssertEqual(desk.rows.map(\.id), ["1","2","3"])
        XCTAssertEqual(desk.rows[1].text, "By train.")
        XCTAssertEqual(desk.threads.first?.computer, "Studio")
        XCTAssertEqual(desk.current, "a")
        XCTAssertEqual(desk.text, "hello")
        try desk.apply(frame(#"{"current":null,"draft":"","rows":{"from":0,"gone":3,"fresh":[]}}"#))
        XCTAssertNil(desk.current)
        XCTAssertEqual(desk.text, "")
        XCTAssertTrue(desk.rows.isEmpty)
    }

    @MainActor
    func testRejectsABrokenSpliceWithoutShowingHalfAFrame() async throws {
        let desk = PhoneDesk { _ in nil }
        try desk.apply(frame(#"{"current":"a","draft":"safe"}"#))
        for (from, gone) in [(-1, 0), (0, -1), (1, 0), (0, Int.max)] {
            let bad = #"{"current":"b","draft":"wrong","rows":{"from":\#(from),"gone":\#(gone),"fresh":[]}}"#
            XCTAssertThrowsError(try desk.apply(frame(bad)))
        }
        XCTAssertEqual(desk.current, "a")
        XCTAssertEqual(desk.text, "safe")
    }

    @MainActor
    func testSendUsesExactlyWhatWasOnScreenBehindSlowEdits() async throws {
        var sent: [String] = []
        let desk = PhoneDesk { sent.append($0); return UInt64(sent.count) }
        try desk.apply(frame(#"{"current":"a","draft":""}"#))
        desk.edit("w")
        desk.edit("wh")
        desk.edit("why?")
        desk.send()
        desk.send()
        try desk.apply(frame(#"{"draft":"w"}"#, ack: 1))
        XCTAssertEqual(desk.text, "why?")
        try desk.apply(frame(#"{"draft":"why?"}"#, ack: 2))
        XCTAssertEqual(sent.count, 3)
        XCTAssertEqual(try command(sent[1]), ["action":"edit", "thread":"a", "text":"why?", "was":"w"])
        XCTAssertEqual(try command(sent[2]), ["action":"send", "thread":"a", "text":"why?"])
        try desk.apply(frame(#"{"draft":""}"#, ack: 3))
        XCTAssertEqual(desk.text, "")
    }

    @MainActor
    func testDeletedSessionCannotSendItsWordsIntoAnother() async throws {
        var sent: [String] = []
        let desk = PhoneDesk { sent.append($0); return UInt64(sent.count) }
        try desk.apply(frame(#"{"current":"a","draft":"old"}"#))
        desk.edit("private words")
        desk.send()
        try desk.apply(frame(#"{"current":"b","draft":"new"}"#, ack: 1))
        XCTAssertEqual(desk.text, "new")
        XCTAssertEqual(desk.unsaved, "private words")
        XCTAssertEqual(sent.count, 1)
    }

    @MainActor
    func testTheBridgeRefusingAnEditNeverClearsTheBox() async throws {
        let desk = PhoneDesk { _ in nil }
        try desk.apply(frame(#"{"current":"a","draft":"w"}"#))
        desk.edit("whole")
        desk.send()
        try desk.apply(frame(#"{"reach":"Away"}"#))
        XCTAssertEqual(desk.text, "whole")
        XCTAssertNotNil(desk.note)
    }

    @MainActor
    func testFocusWhileSendingDoesNotDropOrDelayTyping() async throws {
        var sent: [String] = []
        let desk = PhoneDesk { sent.append($0); return UInt64(sent.count) }
        try desk.apply(frame(#"{"current":"a","draft":"hi"}"#))
        desk.send()
        desk.press(.init(action: .active, reading: false))
        XCTAssertEqual(sent.count, 2)
        try desk.apply(frame(#"{"draft":""}"#, ack: 2))
        desk.press(.init(action: .active, reading: true))
        desk.edit("back")
        XCTAssertEqual(desk.text, "back")
        XCTAssertEqual(sent.count, 4)
    }

    private func command(_ text: String) throws -> [String:String] {
        try XCTUnwrap(JSONSerialization.jsonObject(with: Data(text.utf8)) as? [String:String])
    }

    private func frame(_ view: String, ack: UInt64 = 0) -> Data {
        Data(#"{"ack":\#(ack),"paired":true,"pairing":false,"view":\#(view)}"#.utf8)
    }
}

extension PhoneDeskTests {
    @MainActor
    func testPlainAnswerKeepsItsParagraphsWhenItFinishes() async throws {
        let desk = PhoneDesk { _ in nil }
        try desk.apply(frame(#"{"rows":{"from":0,"gone":0,"fresh":[{"id":"a","md":true,"live":true,"text":"One.\n\nTwo"}]}}"#))
        XCTAssertEqual(desk.rows.first?.paragraphs, ["One.", "Two"])
        try desk.apply(frame(#"{"rows":{"from":0,"gone":1,"fresh":[{"id":"a","md":true,"live":false,"text":"One.\n\nTwo.\nLast."}]}}"#))
        XCTAssertEqual(desk.rows.first?.paragraphs, ["One.", "Two.", "Last."])
        try desk.apply(frame(#"{"rows":{"from":0,"gone":1,"fresh":[{"id":"b","md":true,"live":true,"text":"One.\n\nTwo"}]}}"#))
        try desk.apply(frame(#"{"rows":{"from":0,"gone":1,"fresh":[{"id":"b","md":true,"live":false,"text":"One.\n\n**Two**"}]}}"#))
        XCTAssertNil(desk.rows.first?.paragraphs)
    }
}

extension PhoneDeskTests {
    @MainActor
    func testReadingBackDoesNotLockTheComposerOrReplaceTheVisibleMessages() async throws {
        var sent = [String]()
        let desk = PhoneDesk { sent.append($0); return UInt64(sent.count) }
        try desk.apply(frame(#"""
        {"current":"chat","older":true,"rows":{"from":0,"gone":0,"fresh":[
            {"id":"row100","text":"At the pier.","md":true,"live":false},
            {"id":"row101","text":"Ready.","md":true,"live":false}]}}
        """#))
        let visible = desk.rows
        XCTAssertTrue(desk.press(.init(action: .older, thread: desk.current)))
        XCTAssertFalse(desk.locked)
        desk.edit("Check the marker")
        XCTAssertEqual(sent.count, 2)
        XCTAssertEqual(try command(sent[0]), ["action":"older", "thread":"chat"])
        try desk.apply(frame(#"""
        {"older":false,"rows":{"from":0,"gone":0,"fresh":[{"id":"row99","text":"At the gate."}]}}
        """#, ack: 1))
        XCTAssertEqual(Array(desk.rows.suffix(2)), visible)
        XCTAssertFalse(desk.older)
        XCTAssertEqual(desk.text, "Check the marker")
    }
}
