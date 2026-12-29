import XCTest
@testable import Nova

final class ChatScopeTests: XCTestCase {
    func testListTitleAndDockStayTogetherThroughSmallScrollReversals() {
        var compact = false
        let widths = [0, 45, 43, 35, 9, 2, -30, 21].map { offset in
            compact = ListPosition(distance: CGFloat(offset)).compact(previous: compact)
            return compact
        }
        XCTAssertEqual(widths, [false, true, true, true, true, false, false, false])
    }

    func testDraftHasNoArchiveAndASettledChatCanComeBack() throws {
        let rows = try JSONDecoder().decode([Session].self, from: Data(#"""
        [
            {"id":"1","state":"idle","name":"New","new":true,"canManage":false,"settled":false},
            {"id":"2","state":"idle","name":"Work","canManage":true,"settled":false},
            {"id":"3","state":"idle","name":"Read","canManage":true,"settled":true,"reach":"Away"}
        ]
        """#.utf8))
        XCTAssertNil(rows[0].settleAction)
        XCTAssertEqual(rows[1].settleAction?.settled, true)
        XCTAssertEqual(rows[2].settleAction?.settled, false)
        XCTAssertEqual(rows[2].settleAction?.thread, "3")
        XCTAssertEqual(rows[2].connectionLabel, "Offline")
        XCTAssertNil(rows[1].connectionLabel)
    }

    func testSearchAndProjectIntersectWithoutReorderingTheDesk() throws {
        let rows = try JSONDecoder().decode([Session].self, from: Data(#"""
        [
            {"id":"1","state":"working","name":"Build","project":"Nova","computer":"Studio","agent":"codex"},
            {"id":"2","state":"asks","name":"Ask","project":"Nova","computer":"Laptop","agent":"codex"},
            {"id":"3","state":"idle","name":"Notes","computer":"Laptop","agent":"claude"}
        ]
        """#.utf8))
        XCTAssertEqual(ChatScope.ordered(rows).map(\.id), ["2", "1", "3"])
        var scope = ChatScope()
        XCTAssertFalse(scope.hasFilters(for: Array(rows.prefix(1))))
        XCTAssertTrue(scope.hasFilters(for: rows))
        scope.query = "  CodEX "
        XCTAssertEqual(scope.filter(rows).map(\.id), ["1","2"])
        scope.computer = "Laptop"
        XCTAssertTrue(scope.hasFilters(for: []))
        scope.project = "Nova"
        XCTAssertEqual(scope.filter(rows).map(\.id), ["2"])
        scope.query = "Notes"
        XCTAssertTrue(scope.filter(rows).isEmpty)
        scope = ChatScope()
        XCTAssertEqual(scope.filter(rows).map(\.id), ["1","2","3"])
    }

    @MainActor
    func testSettingsIsADockDestinationAndNewChatReturnsToIt() async throws {
        let desk = PhoneDesk { _ in nil }
        desk.section = .settings
        try desk.apply(Data(#"{"ack":0,"paired":true,"pairing":false,"goes":true,"view":{"current":"sample"}}"#.utf8))
        XCTAssertTrue(desk.reading)
        desk.path.removeLast()
        XCTAssertEqual(desk.section, .settings)
    }
}
