import XCTest
@testable import Nova

final class ChangeLayoutTests: XCTestCase {
    func testGuttersFollowBothSidesAcrossHunksAndFiles() {
        let files = ChangeLayout.files("""
        diff --git a/src/hello.swift b/src/hello.swift
        index 123..456 100644
        --- a/src/hello.swift
        +++ b/src/hello.swift
        @@ -7,2 +11,3 @@ fn
         unchanged
        -old
        +new
        +extra
        @@ -37 +42 @@
        -out
        +in
        --- a/removed file
        +++ /dev/null
        @@ -90 +0,0 @@
        -last
        \\ No newline at end of file
        """)
        XCTAssertEqual(files.map(\.path), ["src/hello.swift", "removed file"])
        XCTAssertEqual(files.map(\.counts), [[3, 2], [0, 1]])
        XCTAssertEqual(files.first?.rows.compactMap(\.number), [11, 8, 12, 13, 37, 42])
        XCTAssertEqual(files.last?.rows.compactMap(\.number), [90])
        XCTAssertEqual(files.first?.rows.first(where: { $0.number == 8 })?.text, "-old")
    }

    func testUnnumberedSnippetDoesNotInventASourceLocation() {
        let files = ChangeLayout.files("-let opacity = 0.4\n+let opacity = 1.0")
        XCTAssertEqual(files.count, 1)
        XCTAssertNil(files.first?.path)
        XCTAssertEqual(files.first?.counts, [1, 1])
        XCTAssertEqual(files.first?.rows.compactMap(\.number), [])
        XCTAssertEqual(files.first?.rows.map(\.text), ["-let opacity = 0.4", "+let opacity = 1.0"])
    }

    func testHeaderLikeCodeAndInvalidRangesStayReadable() {
        let files = ChangeLayout.files("""
        --- /dev/null
        +++ b/Note
        @@ -1 +1 @@
        --- old value
        +++ new value
        @@ -14 +999999999999999999999 @@
        +still visible
        """)
        XCTAssertEqual(files.count, 1)
        XCTAssertEqual(files.first?.path, "Note")
        XCTAssertEqual(files.first?.counts, [2, 1])
        XCTAssertEqual(files.first?.rows.compactMap(\.number), [1, 1])
        XCTAssertEqual(files.first?.rows.last?.text, "+still visible")
    }
}
