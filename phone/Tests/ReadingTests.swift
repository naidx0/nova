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
}
