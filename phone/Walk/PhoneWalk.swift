import Foundation
import XCTest

@MainActor
final class PhoneWalk: XCTestCase {
    let app = XCUIApplication()

    override func setUpWithError() throws {
        continueAfterFailure = false
    }

    private func picture(_ name: String) {
        let attachment = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }

    private struct Witness: Decodable {
        let paired, sent, up, down: Int
        let relay: Bool
    }

    func testAtTheDesk() async throws {
        let environment = ProcessInfo.processInfo.environment
        let control = try XCTUnwrap(environment["NOVA_FIXTURE"])
        app.launchEnvironment["NOVA_FIXTURE"] = control
        app.launch()
        let join = app.buttons["pair"]
        XCTAssertTrue(join.waitForExistence(timeout: 20))
        picture("01 Pair")
        join.tap()
        let session = app.buttons.matching(NSPredicate(format: "label CONTAINS %@ AND label CONTAINS %@",
                                                        "Harbour lights", "Studio")).firstMatch
        XCTAssertTrue(session.waitForExistence(timeout: 40))
        picture("02 Sessions")
        session.tap()
        let field = app.descendants(matching: .any)["message"]
        XCTAssertTrue(field.waitForExistence(timeout: 12))
        field.tap()
        field.typeText("say Back at the gate")
        picture("03 Message")
        app.buttons["send"].tap()
        let response = app.descendants(matching: .any).matching(
            NSPredicate(format: "identifier BEGINSWITH 'reply.' AND label == %@", "Back at the gate")
        ).firstMatch
        XCTAssertTrue(response.waitForExistence(timeout: 20))
        picture("04 Reply")

        // Count turns on the other side while the encrypted connection is still alive.
        let base = try XCTUnwrap(URL(string: control))
        let (body, result) = try await URLSession.shared.data(from: base.appending(path: "proof"))
        XCTAssertEqual((result as? HTTPURLResponse)?.statusCode, 200)
        let proof = try JSONDecoder().decode(Witness.self, from: body)
        XCTAssertEqual(proof.paired, 1)
        XCTAssertEqual(proof.sent, 1)
        XCTAssertTrue(proof.relay)
        XCTAssertGreaterThan(proof.up, 0)
        XCTAssertGreaterThan(proof.down, 0)
        print("Host saw \(proof.paired) pairing, \(proof.sent) turn, relay \(proof.relay), up \(proof.up), down \(proof.down).")
    }
}
