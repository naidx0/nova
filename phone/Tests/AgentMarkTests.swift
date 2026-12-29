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

    @MainActor
    func testDesktopIconsDrawAsTemplates() throws {
        let icons = ["chat", "chat-new", "usage", "settings", "inbox",
                     "macbook", "desktop", "imac", "studio", "mini", "tower", "server", "phone",
                     "terminal", "folder", "stop", "cell-asks", "cell-done", "cell-error"]
        for name in icons {
            let image = try XCTUnwrap(UIImage(named: "nova-" + name), name)
            XCTAssertEqual(image.renderingMode, .alwaysTemplate, name)
            XCTAssertGreaterThan(image.size.width, 0, name)
            XCTAssertEqual(image.size.width, image.size.height, name)

            // A vector can load even when none of its paths drew.
            let bitmap = try XCTUnwrap(CGContext(
                data: nil, width: 32, height: 32, bitsPerComponent: 8, bytesPerRow: 128,
                space: CGColorSpaceCreateDeviceRGB(),
                bitmapInfo: CGBitmapInfo.byteOrder32Big.rawValue | CGImageAlphaInfo.premultipliedLast.rawValue
            ))
            let bounds = CGRect(x: 0, y: 0, width: 32, height: 32)
            bitmap.clear(bounds)
            UIGraphicsPushContext(bitmap)
            defer { UIGraphicsPopContext() }
            image.draw(in: bounds)
            let bytes = try XCTUnwrap(bitmap.data).assumingMemoryBound(to: UInt8.self)
            let ink = stride(from: 3, to: 32 * 128, by: 4).filter { bytes[$0] > 0 }.count
            XCTAssertGreaterThan(ink, 0, name)
            XCTAssertLessThan(ink, 32 * 32, name)
        }
    }
}
#endif
