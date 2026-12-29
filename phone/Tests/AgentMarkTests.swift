#if canImport(UIKit)
import XCTest
import UIKit
@testable import Nova

final class AgentMarkTests: XCTestCase {
    @MainActor
    func testDesktopMarksShipInThePhoneApp() throws {
        for name in ["claude", "codex", "antigravity", "grok", "omp", "devin"] {
            let image = try XCTUnwrap(UIImage(named: "agent-" + name), name)
            XCTAssertGreaterThan(image.size.width, 0)
            XCTAssertEqual(image.renderingMode, .alwaysTemplate)
        }
    }
}
#endif
