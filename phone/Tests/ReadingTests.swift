import XCTest
@testable import Nova

final class ReadingTests: XCTestCase {
    func testMixedRowsRetainFilesAndAgentMessages() throws {
        let rows = try JSONDecoder().decode([TalkRow].self, from: Data(#"""
        [
          {"id":"a","by":"you","files":["receipt.jpg"]},
          {"id":"b","files":[["src/test.rs",4,2]]},
          {"id":"c","made":[{"file":"photo.png","kind":"picture","name":"photo.png"}]},
          {"id":"d","passed":[{"between":"From Nova","says":"Checked","answer":true}],"opens":true},
          {"id":"e","open":true,"changed":true,"lines":[2,4],"out":"-old\n+new"}
        ]
        """#.utf8))
        XCTAssertEqual(rows[0].files?.first?.name, "receipt.jpg")
        XCTAssertNil(rows[0].files?.first?.lines)
        XCTAssertEqual(rows[1].files?.first?.name, "test.rs")
        XCTAssertEqual(rows[1].files?.first?.lines, [4, 2])
        XCTAssertEqual(rows[2].made?.first?.file, "photo.png")
        XCTAssertEqual(rows[3].passed?.first?.says, "Checked")
        XCTAssertEqual(rows[4].changed, true)
    }

    func testDiffFencesAndTablesKeepTheirContents() {
        let blocks = ReadingBlock.parse("""
        # Total
        | Work | Time |
        | :--- | ---: |
        | A\\|B | 3 |

        ```diff
        --- a
        +++ b
        -red
        +green
        ```
        **Done**
        """)
        XCTAssertEqual(blocks, [.heading("Total"), .table([["Work", "Time"], ["A|B","3"]]),
                                .diff("--- a\n+++ b\n-red\n+green"), .words("**Done**")])
        XCTAssertEqual(ReadingBlock.parse("```rust\n-1\n\n| no |"), [.code("-1\n\n| no |")])
    }

    func testDurationAndStepsStayTogetherBeforeTheAnswer() throws {
        let rows = try JSONDecoder().decode([TalkRow].self, from: Data(#"""
        [
          {"id":"a","by":"you","text":"Check"},
          {"id":"fold","fold":"Worked for 7 s","about":"2 steps","open":true},
          {"id":"step","verb":"Read","inside":1},
          {"id":"reply","md":true,"text":"Done","live":false},
          {"id":"next","fold":"Worked for 3 s","open":false},
          {"id":"question","ask":"q","text":"Which?"},
          {"id":"live","md":true,"text":"Going","live":true}
        ]
        """#.utf8))
        XCTAssertEqual(Transcript(rows: rows).rows.map(\.id), ["a","fold","step","reply","next","question","live"])
        XCTAssertEqual(Transcript(rows: rows).rows[1].fold, "Worked for 7 s")
        XCTAssertEqual(Transcript(rows: rows).newest, "reply")
        XCTAssertNil(Transcript(rows: Array(rows.suffix(3))).newest)
    }
}

extension ReadingTests {
    func testCompletedProseIsPreparedByTheDecoderBeforeMainActorDelivery() throws {
        let update = try JSONDecoder().decode(RowChange.self, from: Data(#"""
        {"from":0,"gone":0,"fresh":[
            {"id":"p","md":true,"live":false,"text":"Hello 🪴\n\nAnother\nline."},
            {"id":"f","md":true,"live":false,"text":"Hello\n\n**bold**"},
            {"id":"l","md":true,"live":true,"text":"One\n\nTwo"},
            {"id":"c","md":true,"live":false,"text":"# Words\n\nHello"}
        ]}
        """#.utf8))
        XCTAssertEqual(update.fresh[0].paragraphs, ["Hello 🪴", "Another", "line."])
        XCTAssertTrue(update.fresh.dropFirst().allSatisfy { $0.paragraphs == nil })
    }

    func testStreamingParagraphsKeepIdentityAndExactWords() {
        let line = String(repeating: "雪 🌒  tide\t", count: 60)
        let original = line + "\n\n" + line
        let more = original + " brighter\n\n" + line
        XCTAssertEqual(StreamingText.blocks(original).first, line)
        XCTAssertEqual(StreamingText.blocks(more).first, line)
        for text in [original, more, "a\n\n\nb\n\n", " ", "one\ntwo", ""] {
            XCTAssertEqual(StreamingText.blocks(text).joined(separator: "\n\n"), text)
        }
    }
}

extension ReadingTests {
    @MainActor
    func testLiveProseKeepsItsLastLineWhenTheAnswerFinishes() async throws {
        let desk = PhoneDesk { _ in nil }
        func update(_ text: String, live: Bool = true) throws -> TalkRow {
            let row: [String: Any] = ["id": "a", "md": true, "live": live, "text": text]
            let change: [String: Any] = ["from": 0, "gone": desk.rows.count, "fresh": [row]]
            let frame: [String: Any] = ["ack": 0, "paired": true, "pairing": false, "view": ["rows": change]]
            try desk.apply(JSONSerialization.data(withJSONObject: frame))
            return try XCTUnwrap(desk.rows.first)
        }

        let prefix = (1...199).map { "Pass \($0)" }.joined(separator: "\n\n")
        let last = prefix + "\n\nTide 🌊\nAll done."
        _ = try update(prefix)
        _ = try update(prefix + "\n\nTide 🌊\n")
        let live = try update(last)
        let final = try update(last, live: false)
        XCTAssertEqual(live.text, last)
        XCTAssertEqual(final.text, last)
        XCTAssertEqual(live.paragraphs?.count, 201)
        XCTAssertEqual(live.paragraphs?.last, "All done.")
        XCTAssertTrue(live.paragraphs == final.paragraphs)

        _ = try update("Original\nline\n\nPartial")
        let edited = try update("New\nline\n\nNext\npart")
        XCTAssertEqual(edited.paragraphs, ["New", "line", "Next", "part"])
        let code = "New\nline\n\n```swift\nlet a = 2\n```"
        XCTAssertEqual(try update(code).paragraphs, StreamingText.blocks(code))
        XCTAssertNil(try update(code, live: false).paragraphs)
    }

    func testLiveLineBreaksAndLateMarkdownSurviveEdits() {
        var stream = ParagraphStream(markdown: true)
        let first = "雪 🌊\n"
        stream.accept(first)
        XCTAssertEqual(stream.closedBytes, first.utf8.count)
        for suffix in ["", "\n", "\nnext", "\nnext\npart", "\nnext\npart\n\n"] {
            stream.accept(first + suffix)
            XCTAssertEqual(stream.blocks, StreamingText.proseLines(first + suffix))
        }
        let tail = first + "\nnext\npart\n\n"
        for suffix in ["**", "**bold**", "**bold**\nstep"] {
            stream.accept(tail + suffix)
            XCTAssertEqual(stream.blocks.joined(separator: "\n\n"), tail + suffix)
        }
        stream.accept(tail + "corrected")
        XCTAssertEqual(stream.blocks, ["雪 🌊", "next", "part", "corrected"])
    }

    func testAppendOnlyReplacesLiveTailAndHandlesRewriting() {
        var stream = ParagraphStream()
        let first = String(repeating: "one 🌊 ", count: 400)
        for value in [first, first + "\n", first + "\n\nnext", first + "\n\nnext\n\n", "other\n\ntext", ""] {
            stream.accept(value)
            XCTAssertEqual(stream.blocks.joined(separator: "\n\n"), value)
            if value.hasPrefix(first + "\n\n") {
                XCTAssertEqual(stream.closedBytes, value.hasSuffix("next") ? first.utf8.count + 2 : value.utf8.count)
            }
        }
    }
}

extension ReadingTests {
    func testStreamingKeepsCompletedGroupsStableAcrossTenThousandWords() throws {
        var paragraphs = [String]()
        var previous = [ParagraphGroup]()
        for index in 0..<200 {
            paragraphs.append(String(repeating: "tide ", count: 49) + String(index))
            let current = ParagraphGroup.partition(paragraphs)
            XCTAssertEqual(current.flatMap(\.lines), paragraphs)
            XCTAssertEqual(current.flatMap { $0.lines.indices }, Array(paragraphs.indices))
            XCTAssertEqual(Array(current.prefix(max(0, previous.count - 1))), Array(previous.dropLast()))
            XCTAssertTrue(current.dropLast().allSatisfy(\.closed))
            XCTAssertEqual(current.last?.closed, false)
            previous = current
        }
        XCTAssertLessThan(previous.count, 20)
        paragraphs[1] = "Correction"
        let corrected = ParagraphGroup.partition(paragraphs)
        XCTAssertNotEqual(corrected.first, previous.first)
        XCTAssertEqual(corrected.dropFirst(), previous.dropFirst())
    }
}
