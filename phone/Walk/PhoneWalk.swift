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
        let allowed, steered, stopped: Int
    }

    private func witness(_ base: URL) async throws -> Witness {
        let (body, result) = try await URLSession.shared.data(from: base.appending(path: "proof"))
        XCTAssertEqual((result as? HTTPURLResponse)?.statusCode, 200)
        return try JSONDecoder().decode(Witness.self, from: body)
    }

    private func post(_ action: String, on base: URL) async throws {
        var request = URLRequest(url: base.appending(path: action))
        request.httpMethod = "POST"
        let (_, result) = try await URLSession.shared.data(for: request)
        XCTAssertEqual((result as? HTTPURLResponse)?.statusCode, 200)
    }

    private func words(_ text: String, live: Bool? = nil) -> XCUIElement {
        let prefixes = live == true ? ["words."] : live == false ? ["reply."] : ["words.", "reply."]
        let match = NSCompoundPredicate(orPredicateWithSubpredicates: prefixes.map {
            NSPredicate(format: "identifier BEGINSWITH %@ AND label == %@", $0, text)
        })
        return app.descendants(matching: .any).matching(match).firstMatch
    }

    func testAtTheDesk() async throws {
        let environment = ProcessInfo.processInfo.environment
        let control = try XCTUnwrap(environment["NOVA_FIXTURE"])
        app.launchEnvironment["NOVA_FIXTURE"] = control
        print("Scenario " + (environment["NOVA_CASE"] ?? "default"))
        app.launchArguments += ["-ultraDark", environment["NOVA_ULTRA"] == "1" ? "YES" : "NO"]
        if environment["NOVA_LARGE_TEXT"] == "1" {
            app.launchArguments += ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityXXXL"]
        }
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
        let response = words("Back at the gate", live: false)
        XCTAssertTrue(response.waitForExistence(timeout: 20))
        picture("04 Reply")

        // Count turns on the other side while the encrypted connection is still alive.
        let base = try XCTUnwrap(URL(string: control))
        let proof = try await witness(base)
        XCTAssertEqual(proof.paired, 1)
        XCTAssertEqual(proof.sent, 1)
        XCTAssertTrue(proof.relay)
        XCTAssertGreaterThan(proof.up, 0)
        XCTAssertGreaterThan(proof.down, 0)
        print("Host saw \(proof.paired) pairing, \(proof.sent) turn, relay \(proof.relay), up \(proof.up), down \(proof.down).")

        field.tap()
        field.typeText("Check the beacon")
        app.buttons["send"].tap()
        XCTAssertTrue(words("The beacon", live: true).waitForExistence(timeout: 20))
        picture("05 Stream")
        try await post("continue", on: base)
        XCTAssertTrue(words("The beacon is offline.").waitForExistence(timeout: 20))
        let allow = app.buttons["Allow"]
        XCTAssertTrue(allow.waitForExistence(timeout: 20))
        picture("06 Permission")
        allow.tap()
        XCTAssertTrue(words("Heard Allow").waitForExistence(timeout: 20))

        field.tap()
        field.typeText("Try the east pier")
        let steer = app.buttons["steer"]
        XCTAssertTrue(steer.waitForExistence(timeout: 10))
        picture("07 Steer")
        steer.tap()
        XCTAssertTrue(words("And: Try the east pier").waitForExistence(timeout: 20))
        let stop = app.buttons["stop"]
        XCTAssertTrue(stop.waitForExistence(timeout: 10))
        stop.tap()
        XCTAssertTrue(stop.waitForNonExistence(timeout: 20))
        picture("08 Stopped")
        let actions = try await witness(base)
        XCTAssertEqual(actions.sent, 2)
        XCTAssertEqual(actions.allowed, 1)
        XCTAssertEqual(actions.steered, 1)
        XCTAssertEqual(actions.stopped, 1)

        try await post("pause", on: base)
        let offline = app.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", "Offline")).firstMatch
        XCTAssertTrue(offline.waitForExistence(timeout: 40))
        field.tap()
        field.typeText("Check again")
        app.buttons["send"].tap()
        let queued = app.descendants(matching: .any).matching(
            NSPredicate(format: "identifier BEGINSWITH 'sent.' AND label == %@", "Check again")
        ).firstMatch
        XCTAssertTrue(queued.waitForExistence(timeout: 10))
        picture("09 Offline")
        let paused = try await witness(base)
        XCTAssertEqual(paused.sent, 2)
        try await post("resume", on: base)
        XCTAssertTrue(words("The light is back.", live: false).waitForExistence(timeout: 40))
        XCTAssertTrue(offline.waitForNonExistence(timeout: 10))
        picture("10 Reconnected")
        let ended = try await witness(base)
        XCTAssertEqual(ended.sent, 3)
        XCTAssertEqual(ended.paired, 1)
        XCTAssertTrue(ended.relay)
    }
}
