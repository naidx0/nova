import XCTest
@testable import Nova

final class QuestionTests: XCTestCase {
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
