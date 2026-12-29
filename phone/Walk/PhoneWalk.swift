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

    // Lists can omit offscreen rows from the accessibility tree at large type.
    private func reveal(_ element: XCUIElement, in list: XCUIElement, towardTop: Bool = false) {
        for _ in 0..<8 {
            if element.exists && element.isHittable { return }
            if towardTop { list.swipeDown(velocity: .slow) }
            else { list.swipeUp(velocity: .slow) }
        }
        XCTAssertTrue(element.exists && element.isHittable)
    }

    // A floating toolbar can leave a sliver hittable while covering the tap point.
    private func revealHome(_ element: XCUIElement, towardTop: Bool = false) {
        let list = app.collectionViews.firstMatch
        for _ in 0..<12 {
            var down = towardTop
            if element.exists {
                let frame = element.frame
                let top = app.navigationBars.firstMatch.frame.maxY + 8
                let bottom = app.buttons["newSession"].frame.minY - 16
                if frame.midY > top + 22 && frame.midY < bottom - 22 && element.isHittable {
                    return
                }
                down = frame.midY < (top + bottom) / 2
            }
            let start = list.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: down ? 0.32 : 0.68))
            let end = list.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: down ? 0.68 : 0.32))
            start.press(forDuration: 0.08, thenDragTo: end, withVelocity: .slow, thenHoldForDuration: 0.2)
        }
        XCTFail("Home target obscured: " + element.debugDescription)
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

    private func emptyLaunch() throws -> Double {
        app.launchEnvironment["NOVA_EMPTY"] = "1"
        app.launchEnvironment["NOVA_LAUNCHED_AT"] = String(ProcessInfo.processInfo.systemUptime)
        app.launch()
        let marker = app.staticTexts["baseline.frame"]
        XCTAssertTrue(marker.waitForExistence(timeout: 30))
        let duration = try XCTUnwrap(Double(marker.label))
        XCTAssertTrue(duration.isFinite && duration > 0)
        app.terminate()
        app.launchEnvironment.removeValue(forKey: "NOVA_EMPTY")
        return duration
    }

    // Two launches of the same binary per sample. Each starts from a terminated
    // process. Only the paired launch opens the desk from the original walk.
    private func coldStarts(_ base: URL) async throws {
        let before = try await witness(base)
        app.terminate()
        for index in 1...3 {
            print("Cold start pair \(index)")
            app.launchEnvironment["NOVA_START_SAMPLE"] = "empty-\(index)"
            app.launchEnvironment.removeValue(forKey: "NOVA_EMPTY_FRAME_MS")
            let empty = try emptyLaunch()
            app.launchEnvironment["NOVA_START_SAMPLE"] = "paired-\(index)"
            app.launchEnvironment["NOVA_EMPTY_FRAME_MS"] = String(empty)
            app.launchEnvironment["NOVA_LAUNCHED_AT"] = String(ProcessInfo.processInfo.systemUptime)
            app.launch()
            let session = app.buttons.matching(NSPredicate(
                format: "label CONTAINS %@ AND label CONTAINS %@", "Dock colours", "Studio"
            )).firstMatch
            XCTAssertTrue(session.waitForExistence(timeout: 30))
            XCTAssertFalse(app.buttons["pair"].exists)
            // Verify the restored desk becomes live without another invitation.
            let connected = app.buttons.matching(NSPredicate(
                format: "label CONTAINS %@ AND label CONTAINS %@ AND NOT (label CONTAINS 'Connecting') AND NOT (label CONTAINS 'Offline')",
                "Dock colours", "Studio"
            )).firstMatch
            XCTAssertTrue(connected.waitForExistence(timeout: 40))
            XCTAssertTrue(app.buttons["home.allow"].waitForExistence(timeout: 40))
            let proof = try await witness(base)
            XCTAssertEqual(proof.paired, 1)
            XCTAssertEqual(proof.sent, before.sent)
            XCTAssertEqual(proof.allowed, before.allowed)
            XCTAssertTrue(proof.relay)
            app.terminate()
        }
    }

    func testAtTheDesk() async throws {
        let environment = ProcessInfo.processInfo.environment
        let control = try XCTUnwrap(environment["NOVA_WALK_URL"])
        struct Endpoint: Decodable { let relay: String }
        let route = try XCTUnwrap(URL(string: control)).appending(path: "relay")
        let (data, _) = try await URLSession.shared.data(from: route)
        app.launchEnvironment["NOVA_TEST_RELAY"] = try JSONDecoder().decode(Endpoint.self, from: data).relay
        app.launchEnvironment["NOVA_FIXTURE"] = control
        print("Scenario " + (environment["NOVA_CASE"] ?? "default"))
        app.launchArguments += ["-ultraDark", environment["NOVA_ULTRA"] == "1" ? "YES" : "NO"]
        if environment["NOVA_LARGE_TEXT"] == "1" {
            app.launchArguments += ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityXXXL"]
        }
        let measure = environment["NOVA_CASE"] == "phone"
        if measure {
            app.launchEnvironment["NOVA_WALK_PROFILE"] = UUID().uuidString
            app.launchEnvironment["NOVA_METRICS"] = "1"
            let empty = try emptyLaunch()
            app.launchEnvironment["NOVA_EMPTY_FRAME_MS"] = String(empty)
            app.launchEnvironment["NOVA_LAUNCHED_AT"] = String(ProcessInfo.processInfo.systemUptime)
        }
        app.launch()
        let join = app.buttons["pair"]
        XCTAssertTrue(join.waitForExistence(timeout: 20))
        picture("01 Pair")
        app.buttons["pair.manual"].tap()
        XCTAssertTrue(app.secureTextFields["pair.link"].waitForExistence(timeout: 10))
        picture("18 PairingLink")
        app.buttons["Cancel"].tap()
        join.tap()
        let session = app.buttons.matching(NSPredicate(format: "label CONTAINS %@ AND label CONTAINS %@ AND NOT (label CONTAINS 'Connecting')",
                                                        "Harbour lights", "Studio")).firstMatch
        guard session.waitForExistence(timeout: 40),
              session.wait(for: \.isHittable, toEqual: true, timeout: 10) else {
            picture("20 PairFailure")
            XCTFail("A connected session never appeared after scanning")
            return
        }
        picture("02 Sessions")
        app.buttons["Computers"].tap()
        XCTAssertTrue(app.navigationBars["Computers"].waitForExistence(timeout: 10))
        picture("19 Computers")
        app.navigationBars.buttons.element(boundBy: 0).tap()
        session.tap()
        let field = app.descendants(matching: .any)["message"]
        XCTAssertTrue(field.waitForExistence(timeout: 12))
        field.tap()
        field.typeText("say Back at the gate")
        XCTAssertTrue(app.buttons["send"].wait(for: \.isEnabled, toEqual: true, timeout: 10))
        picture("03 Message")
        print("NOVA_SENT_AT \(Date().timeIntervalSince1970)")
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
        reveal(allow, in: app.scrollViews.firstMatch, towardTop: true)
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
        print("NOVA_SENT_AT \(Date().timeIntervalSince1970)")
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
        let lastReply = words("The light is back.", live: false)
        XCTAssertLessThanOrEqual(lastReply.frame.maxY, field.frame.minY)
        XCTAssertTrue(lastReply.isHittable)
        picture("10 Reconnected")
        let ended = try await witness(base)
        XCTAssertEqual(ended.sent, 3)
        XCTAssertEqual(ended.paired, 1)
        XCTAssertTrue(ended.relay)

        app.navigationBars.buttons.element(boundBy: 0).tap()
        let newSession = app.buttons["newSession"]
        XCTAssertTrue(newSession.waitForExistence(timeout: 10))
        newSession.tap()
        XCTAssertTrue(field.waitForExistence(timeout: 10))
        field.tap()
        field.typeText("Check the tide")
        XCTAssertTrue(app.buttons["send"].wait(for: \.isEnabled, toEqual: true, timeout: 10))
        picture("11 New")
        app.buttons["send"].tap()
        XCTAssertTrue(words("High tide at noon.", live: false).waitForExistence(timeout: 20))
        app.navigationBars.buttons.element(boundBy: 0).tap()
        XCTAssertTrue(newSession.waitForExistence(timeout: 10))

        // A different session on the computer needs permission while the phone stays on Home.
        try await post("permission", on: base)
        let homeAllow = app.buttons["home.allow"]
        XCTAssertTrue(homeAllow.waitForExistence(timeout: 20))
        revealHome(homeAllow)
        picture("12 Home")
        let list = app.collectionViews.firstMatch
        if environment["NOVA_LARGE_TEXT"] == "1" {
            XCTAssertLessThanOrEqual(list.frame.maxY, newSession.frame.minY)
        }
        let target = homeAllow.frame
        let bounds = list.frame
        XCTAssertTrue(bounds.contains(CGPoint(x: target.midX, y: target.midY)))
        let center = CGVector(dx: target.midX - bounds.minX, dy: target.midY - bounds.minY)
        print("NOVA_SENT_AT \(Date().timeIntervalSince1970)")
        list.coordinate(withNormalizedOffset: .zero).withOffset(center).tap()
        XCTAssertTrue(homeAllow.waitForNonExistence(timeout: 20))
        XCTAssertTrue(newSession.exists)
        app.buttons["inbox"].tap()
        let card = app.buttons["inbox.row"].firstMatch
        XCTAssertTrue(card.waitForExistence(timeout: 20))
        if card.value as? String == "Collapsed" { card.tap() }
        let primary = app.buttons["inbox.action"].firstMatch
        XCTAssertTrue(primary.waitForExistence(timeout: 12))
        let inboxList = app.collectionViews.firstMatch
        reveal(primary, in: inboxList)
        XCTAssertTrue(primary.label.contains("Go on"))
        picture("13 Inbox")
        reveal(card, in: inboxList, towardTop: true)
        card.press(forDuration: 0.8)
        let clear = app.buttons.matching(NSPredicate(format: "label == %@", "Clear")).firstMatch
        XCTAssertTrue(clear.waitForExistence(timeout: 5))
        clear.tap()
        let confirm = app.buttons["inbox.confirm"]
        if confirm.waitForExistence(timeout: 1) { confirm.tap() }
        XCTAssertTrue(card.waitForNonExistence(timeout: 15))
        picture("14 Cleared")
        let final = try await witness(base)
        XCTAssertEqual(final.allowed, 2)
        XCTAssertEqual(final.sent, 5)
        XCTAssertEqual(final.paired, 1)
        XCTAssertTrue(final.relay)

        app.navigationBars.buttons.element(boundBy: 0).tap()
        XCTAssertTrue(newSession.waitForExistence(timeout: 10))
        try await post("day", on: base)
        revealHome(homeAllow, towardTop: true)
        XCTAssertTrue(homeAllow.waitForExistence(timeout: 20))
        picture("15 Sessions")
        let dock = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "Dock colours")).firstMatch
        revealHome(dock)
        dock.tap()
        let changes = app.buttons["Changes"]
        XCTAssertTrue(changes.waitForExistence(timeout: 15))
        changes.tap()
        XCTAssertTrue(app.navigationBars["Changes"].waitForExistence(timeout: 10))
        picture("16 Changes")

        guard measure else { return }
        app.buttons["Done"].tap()
        XCTAssertTrue(field.waitForExistence(timeout: 10))
        field.tap()
        field.typeText("Read the logbook")
        app.buttons["send"].tap()
        // Keep accessibility snapshots out of both 16-second windows and the calibration pause.
        try await Task.sleep(for: .seconds(42))
        let end = app.staticTexts["All harbour checks are complete and the log is closed."]
        XCTAssertTrue(end.waitForExistence(timeout: 45))
        XCTAssertTrue(stop.waitForNonExistence(timeout: 10))
        picture("17 Logbook")
        try await coldStarts(base)
    }
}
