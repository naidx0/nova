import XCTest

@MainActor
final class PhoneWalk: XCTestCase {
    let app = XCUIApplication()

    override func setUpWithError() throws {
        continueAfterFailure = false
    }

    func testAtTheDesk() throws {
        let environment = ProcessInfo.processInfo.environment
        let control = try XCTUnwrap(environment["NOVA_FIXTURE"])
        app.launchEnvironment["NOVA_FIXTURE"] = control
        app.launch()
        let join = app.buttons["pair"]
        XCTAssertTrue(join.waitForExistence(timeout: 20))
        join.tap()
        let session = app.buttons.matching(NSPredicate(format: "label CONTAINS %@ AND label CONTAINS %@",
                                                        "Harbour lights", "Studio")).firstMatch
        XCTAssertTrue(session.waitForExistence(timeout: 40))
        session.tap()
        let field = app.descendants(matching: .any)["message"]
        XCTAssertTrue(field.waitForExistence(timeout: 12))
        field.tap()
        field.typeText("say Back at the gate")
        app.buttons["send"].tap()
        let response = app.descendants(matching: .any).matching(
            NSPredicate(format: "identifier BEGINSWITH 'reply.' AND label == %@", "Back at the gate")
        ).firstMatch
        XCTAssertTrue(response.waitForExistence(timeout: 20))
    }
}
