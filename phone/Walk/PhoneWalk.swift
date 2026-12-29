import Foundation
import XCTest

@MainActor
final class PhoneWalk: XCTestCase {
    let app = XCUIApplication()
    private let black = ProcessInfo.processInfo.environment["NOVA_ULTRA"] == "1"

    override func setUpWithError() throws {
        continueAfterFailure = false
    }

    private var step = "Launch" {
        didSet { print("NOVA_STEP " + step) }
    }

    private struct FailedStep: Error, CustomStringConvertible {
        let description: String
    }

    // A failed XCTest assertion may return to an async caller. Throw explicitly
    // so no later step can be labelled with a picture of the previous screen.
    private func require(_ condition: Bool, line: UInt = #line) throws {
        guard condition, (testRun?.failureCount ?? 0) == 0 else {
            throw FailedStep(description: "\(step) failed at PhoneWalk.swift:\(line)")
        }
    }

    private func picture(_ name: String) throws {
        guard (testRun?.failureCount ?? 0) == 0 else { throw FailedStep(description: step) }
        attach(name)
        // A timed-out screenshot can return a 1x1 placeholder and set an
        // XCTest failure. Attribute it to this step before advancing.
        try require((testRun?.failureCount ?? 0) == 0)
    }

    private func attach(_ name: String) {
        let attachment = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }

    // Lists can omit offscreen rows from the accessibility tree.
    private func reveal(_ element: XCUIElement, in list: XCUIElement, towardTop: Bool = false) throws {
        for _ in 0..<8 {
            if element.exists && element.isHittable { return }
            if towardTop { list.swipeDown(velocity: .slow) }
            else { list.swipeUp(velocity: .slow) }
        }
        try require(element.exists && element.isHittable)
    }

    // A floating toolbar can leave a sliver hittable while covering the tap point.
    private func revealHome(_ element: XCUIElement, towardTop: Bool = false) throws {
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
        try require(false)
    }

    private struct Witness: Decodable {
        let paired, sent, up, down: Int
        let secondPaired: Int?
        let relay: Bool
        let allowed, steered, stopped: Int
    }

    private func witness(_ base: URL) async throws -> Witness {
        let request = URLRequest(url: base.appending(path: "proof"), cachePolicy: .reloadIgnoringLocalCacheData)
        let (body, result) = try await URLSession.shared.data(for: request)
        try require((result as? HTTPURLResponse)?.statusCode == 200)
        return try JSONDecoder().decode(Witness.self, from: body)
    }

    // Connections can briefly have no selected path after the relay restarts.
    // Require a current path and verify that no action repeated while waiting.
    private func reconnectedWitness(_ base: URL) async throws -> Witness {
        let first = try await witness(base)
        if first.relay { return first }
        let deadline = ContinuousClock.now.advanced(by: .seconds(10))
        repeat {
            try await Task.sleep(for: .milliseconds(200))
            let next = try await witness(base)
            try require(next.sent == first.sent && next.allowed == first.allowed && next.paired == first.paired)
            if next.relay { return next }
        } while ContinuousClock.now < deadline
        throw FailedStep(description: "No active relay at " + step)
    }

    private func post(_ action: String, on base: URL) async throws {
        var request = URLRequest(url: base.appending(path: action))
        request.httpMethod = "POST"
        let (_, result) = try await URLSession.shared.data(for: request)
        try require((result as? HTTPURLResponse)?.statusCode == 200)
    }

    private func words(_ text: String, live: Bool? = nil) -> XCUIElement {
        let prefixes = live == true ? ["words."] : live == false ? ["reply."] : ["words.", "reply."]
        let match = NSCompoundPredicate(orPredicateWithSubpredicates: prefixes.map {
            NSPredicate(format: "identifier BEGINSWITH %@ AND label == %@", $0, text)
        })
        if live == true { return app.staticTexts.matching(match).firstMatch }
        return app.descendants(matching: .any).matching(match).firstMatch
    }

    private func draft(_ text: String) throws {
        let value = NSPredicate(format: "identifier == 'message' AND value == %@", text)
        let editor = app.descendants(matching: .any).matching(value).firstMatch
        try require(editor.waitForExistence(timeout: 10))
    }

    private func emptyLaunch(_ index: Int) throws -> Double {
        app.launchEnvironment["NOVA_START_SAMPLE"] = "empty-\(index)"
        app.launchEnvironment.removeValue(forKey: "NOVA_EMPTY_FRAME_MS")
        app.launchEnvironment["NOVA_EMPTY"] = "1"
        app.launchEnvironment["NOVA_LAUNCHED_AT"] = String(ProcessInfo.processInfo.systemUptime)
        app.launch()
        let marker = app.staticTexts["baseline.frame"]
        try require(marker.waitForExistence(timeout: 30))
        let duration = try XCTUnwrap(Double(marker.label))
        try require(duration.isFinite && duration > 0)
        app.terminate()
        app.launchEnvironment.removeValue(forKey: "NOVA_EMPTY")
        app.launchEnvironment.removeValue(forKey: "NOVA_START_SAMPLE")
        return duration
    }

    // Two launches of the same binary per sample. Each starts from a terminated
    // process. Only the paired launch opens the desk from the original walk.
    private func coldStarts(_ base: URL) async throws {
        let before = try await witness(base)
        app.terminate()
        for index in 1...3 {
            print("Cold start pair \(index)")
            let empty = try emptyLaunch(index)
            app.launchEnvironment["NOVA_START_SAMPLE"] = "paired-\(index)"
            app.launchEnvironment["NOVA_EMPTY_FRAME_MS"] = String(empty)
            app.launchEnvironment["NOVA_LAUNCHED_AT"] = String(ProcessInfo.processInfo.systemUptime)
            app.launch()
            let session = app.buttons.matching(NSPredicate(
                format: "label CONTAINS %@ AND label CONTAINS %@", "Dock colours", "Studio"
            )).firstMatch
            try require(session.waitForExistence(timeout: 30))
            try require(!app.buttons["pair"].exists)
            // Verify the restored desk becomes live without another invitation.
            let connected = app.buttons.matching(NSPredicate(
                format: "label CONTAINS %@ AND label CONTAINS %@ AND NOT (label CONTAINS 'Connecting') AND NOT (label CONTAINS 'Offline')",
                "Dock colours", "Studio"
            )).firstMatch
            try require(connected.waitForExistence(timeout: 40))
            try require(app.buttons["home.allow"].waitForExistence(timeout: 40))
            // A terminated process leaves an old route until the new one is selected.
            // Check the counts throughout the wait, then require the active relay.
            let proof = try await reconnectedWitness(base)
            try require(proof.paired == 1)
            try require(proof.sent == before.sent)
            try require(proof.allowed == before.allowed)
            try require(proof.relay)
            app.terminate()
        }
    }

    // Capture target dimensions on the exact screen being checked. Report
    // every undersized control, even if a later step throws. A geometry
    // defect must not prevent collecting the independent timing samples.
    private var targets = [(name: String, size: CGSize, minimumHeight: CGFloat)]()

    private func measureTarget(_ element: XCUIElement, _ name: String, minimum: CGFloat = 44) {
        targets.append((name, element.frame.size, minimum))
    }

    func testAtTheDesk() async throws {
        defer {
            // Report every undersized target, even if the walk is also throwing.
            continueAfterFailure = true
            for target in targets {
                XCTAssertGreaterThanOrEqual(target.size.width, 44, target.name)
                XCTAssertGreaterThanOrEqual(target.size.height, target.minimumHeight, target.name)
            }
        }
        do {
            try await walk()
        } catch {
            if app.state == .runningForeground { attach("21 \(step)Failure") }
            throw error
        }
    }

    private func firstPictures(base: URL, session: XCUIElement) async throws {
        step = "Computers"
        app.buttons["settings"].tap()
        let pair = app.buttons["pair.more"]
        try require(pair.waitForExistence(timeout: 10))
        pair.tap()
        // The fallback exists during both camera startup and scanning. Wait
        // for the actual preview and verify the same transition on both sheets.
        let preview = app.descendants(matching: .any)["camera.preview"]
        let manual = app.buttons["pair.camera.manual"]
        try require(preview.waitForExistence(timeout: 12))
        try require(manual.wait(for: \.isHittable, toEqual: true, timeout: 10))
        measureTarget(manual, "pair.second.manual")
        try require(manual.frame.minY >= preview.frame.maxY)
        manual.tap()
        try require(preview.waitForNonExistence(timeout: 10))
        try require(app.secureTextFields["pair.link"].waitForExistence(timeout: 10))
        let paste = app.buttons["fixture.paste"]
        try require(paste.waitForExistence(timeout: 10))
        try require(paste.wait(for: \.isHittable, toEqual: true, timeout: 10))
        paste.tap()
        let laptop = app.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", "Laptop")).firstMatch
        try require(laptop.waitForExistence(timeout: 40))
        let linked = try await witness(base)
        try require(linked.paired == 1 && linked.secondPaired == 1)
        step = "Sessions"
        try await post("projects", on: base)
        app.buttons["chats"].tap()
        let home = app.buttons["home.allow"]
        try require(home.waitForExistence(timeout: 20))
        try require(home.isHittable)
        for id in ["filter.projects", "filter.computers"] {
            let menu = app.descendants(matching: .any).matching(identifier: id).firstMatch
            try require(menu.waitForExistence(timeout: 10))
            measureTarget(menu, id)
        }
        try picture("15 Sessions")
        step = "Stream"
        try search("Harbour lights", result: session)
        let editor = app.descendants(matching: .any)["message"]
        try require(editor.waitForExistence(timeout: 10))
        editor.tap()
        editor.typeText("Check the beacon")
        try require(app.buttons["send"].wait(for: \.isEnabled, toEqual: true, timeout: 10))
        app.buttons["send"].tap()
        try require(words("The beacon", live: true).waitForExistence(timeout: 20))
        try picture("05 Stream")
        step = "Permission"
        try await post("continue", on: base)
        let allow = app.buttons["Allow"]
        try require(allow.waitForExistence(timeout: 20))
        try require(allow.isHittable)
        try picture("06 Permission")
        app.navigationBars.buttons.element(boundBy: 0).tap()
        try require(app.buttons["newSession"].waitForExistence(timeout: 10))
        app.buttons["chats.search"].tap()
        step = "Inbox"
        try await post("inbox", on: base)
        app.buttons["inbox"].tap()
        // Record entry before any scrolling. The approval controls can be
        // several cards below the header when earlier sessions need help.
        let group = app.buttons["inbox.group.Needs you"]
        try require(group.wait(for: \.isHittable, toEqual: true, timeout: 20))
        try require(app.navigationBars["Inbox"].exists)
        try picture("13 Inbox")
        let card = app.buttons["inbox.row"].firstMatch
        try require(card.waitForExistence(timeout: 20))
        if card.value as? String == "Collapsed" { card.tap() }
        try require(app.buttons["inbox.action"].firstMatch.waitForExistence(timeout: 12))
        let inbox = app.collectionViews.firstMatch
        let denial = app.buttons["inbox.deny"].firstMatch
        try reveal(denial, in: inbox)
        try require(denial.isHittable)
        try require(inbox.frame.maxY <= app.buttons["newSession"].frame.minY)
        let options = app.buttons.matching(identifier: "inbox.option")
        try reveal(options.element(boundBy: 1), in: inbox)
        try require(options.element(boundBy: 0).label.contains("Fastest"))
        try require(options.element(boundBy: 1).label.contains("Fewest changes"))
        measureTarget(options.element(boundBy: 1), "inbox.option", minimum: 48)
        try picture("27 InboxActions")
        let letter = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "New gate for the island ferry")).firstMatch
        try reveal(letter, in: inbox)
        try picture("26 Mail")
        try inspectTabs()
        step = "New"
        app.buttons["newSession"].tap()
        try newChat()
        for id in ["work.prompt.project", "work.prompt.computer"] {
            let menu = app.descendants(matching: .any)[id]
            try require(menu.waitForExistence(timeout: 10))
            try require(menu.isHittable)
        }
        let model = app.buttons["work.model"]
        try require(model.waitForExistence(timeout: 10))
        try require((model.value as? String)?.contains("High") == true)
        app.navigationBars.buttons.element(boundBy: 0).tap()
        try require(app.navigationBars["Settings"].waitForExistence(timeout: 10))
        step = "Report"
        app.buttons["chats"].tap()
        let report = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "Last ferry home")).firstMatch
        try search("Last ferry home", result: report)
        let last = app.staticTexts["All three checks passed."]
        try require(last.waitForExistence(timeout: 20))
        try reveal(last, in: app.scrollViews.firstMatch)
        try require(app.scrollViews.firstMatch.frame.maxY <= editor.frame.minY)
        try picture("24 Report")
        let first = app.staticTexts["The missing sailing"]
        try reveal(first, in: app.scrollViews.firstMatch, towardTop: true)
        let latest = app.buttons["talk.latest"]
        try require(latest.waitForExistence(timeout: 8))
        try require(latest.frame.maxY <= editor.frame.minY)
        try picture("25 ReportStart")
        latest.tap()
        try require(last.wait(for: \.isHittable, toEqual: true, timeout: 10))
        let proof = try await witness(base)
        try require(proof.paired == 1 && proof.relay && proof.up > 0 && proof.down > 0)
    }

    private func search(_ name: String, result: XCUIElement) throws {
        let search = app.buttons["chats.search"]
        try require(search.waitForExistence(timeout: 10))
        search.tap()
        let query = app.textFields["chats.query"]
        try require(query.waitForExistence(timeout: 10))
        query.tap()
        query.typeText(name + "\n")
        try require(result.wait(for: \.isHittable, toEqual: true, timeout: 12))
        result.tap()
    }

    private func newChat() throws {
        let prompt = app.staticTexts["work.prompt"]
        try require(prompt.waitForExistence(timeout: 10))
        try require(prompt.label == "What’s next?")
        try require(app.descendants(matching: .any)["work.destination"].waitForExistence(timeout: 10))
        try require(app.descendants(matching: .any)["message"].exists)
        try picture("23 NewChat")
    }

    private func inspectTabs(session: XCUIElement? = nil) throws {
        step = "Usage"
        app.buttons["usage"].tap()
        try require(app.navigationBars["Usage"].waitForExistence(timeout: 10))
        if session == nil {
            for amount in ["94% used", "39% used"] {
                let usage = NSPredicate(format: "label CONTAINS %@ OR value CONTAINS %@", amount, amount)
                let meter = app.descendants(matching: .any).matching(usage).firstMatch
                try require(meter.waitForExistence(timeout: 15))
                try require(meter.isHittable)
            }
            try require(!app.staticTexts["No plan limits reported yet."].exists)
        }
        try picture("22 Usage")
        app.buttons["chats"].tap()
        if let session { try require(session.waitForExistence(timeout: 10)) }
        try require(app.navigationBars["Chats"].waitForExistence(timeout: 10))
        step = "Computers"
        app.buttons["settings"].tap()
        try require(app.navigationBars["Settings"].waitForExistence(timeout: 10))
        let computer = app.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", "Studio")).firstMatch
        try require(computer.waitForExistence(timeout: 10))
        let appearance = NSPredicate(format: "label == 'Appearance' AND value == %@", black ? "Black" : "Night")
        try require(app.descendants(matching: .any).matching(appearance).firstMatch.waitForExistence(timeout: 10))
        try picture("19 Computers")
    }

    private func scrollArchive(_ session: XCUIElement, base: URL) async throws {
        step = "Archive"
        session.tap()
        let field = app.descendants(matching: .any)["message"]
        try require(field.waitForExistence(timeout: 15))
        field.tap()
        field.typeText("Read the archive")
        let send = app.buttons["send"]
        try require(send.wait(for: \.isEnabled, toEqual: true, timeout: 10))
        send.tap()
        let end = words("End of archive.", live: false)
        try require(end.waitForExistence(timeout: 180))
        try require(app.buttons["stop"].waitForNonExistence(timeout: 15))
        try require(end.isHittable && end.frame.maxY <= field.frame.minY)
        let proof = try await witness(base)
        try require(proof.sent == 1 && proof.relay)
        try picture("28 Archive")
        let list = app.scrollViews.firstMatch
        for _ in 0..<3 { list.swipeDown(velocity: .fast) }
        let latest = app.buttons["talk.latest"]
        try require(latest.wait(for: \.isHittable, toEqual: true, timeout: 15))
        try require(!end.exists || !end.isHittable)
        try picture("29 Scrolled")
        latest.tap()
        try require(end.waitForExistence(timeout: 15))
        try require(end.wait(for: \.isHittable, toEqual: true, timeout: 10))
    }

    private func walk() async throws {
        let environment = ProcessInfo.processInfo.environment
        let control = try XCTUnwrap(environment["NOVA_WALK_URL"])
        struct Endpoint: Decodable { let relay: String }
        let base = try XCTUnwrap(URL(string: control))
        let route = base.appending(path: "relay")
        let (data, _) = try await URLSession.shared.data(from: route)
        app.launchEnvironment["NOVA_TEST_RELAY"] = try JSONDecoder().decode(Endpoint.self, from: data).relay
        app.launchEnvironment["NOVA_FIXTURE"] = control
        let scenario = try XCTUnwrap(environment["NOVA_CASE"])
        print("Scenario " + scenario)
        app.launchArguments += ["-ultraDark", black ? "YES" : "NO"]
        let scan = scenario == "scan"
        if scan { app.launchEnvironment["NOVA_SCROLL"] = "1" }
        let measure = scenario == "phone"
        if measure {
            app.launchEnvironment["NOVA_WALK_PROFILE"] = UUID().uuidString
            app.launchEnvironment["NOVA_METRICS"] = "1"
            let empty = try emptyLaunch(0)
            app.launchEnvironment["NOVA_EMPTY_FRAME_MS"] = String(empty)
            app.launchEnvironment["NOVA_LAUNCHED_AT"] = String(ProcessInfo.processInfo.systemUptime)
        }
        app.launch()
        step = "Pair"
        let join = app.buttons["pair"]
        try require(join.waitForExistence(timeout: 20))
        try require(join.isHittable)
        try picture("01 Pair")

        step = "Camera"
        join.tap()
        let preview = app.descendants(matching: .any)["camera.preview"]
        let manual = app.buttons["pair.camera.manual"]
        try require(preview.waitForExistence(timeout: 12))
        try require(manual.wait(for: \.isHittable, toEqual: true, timeout: 10))
        try require(app.frame.intersects(preview.frame))
        measureTarget(manual, "pair.camera.manual")
        try picture("20 Camera")

        if scan {
            step = "Scan"
            let feed = app.buttons["fixture.scan"]
            try require(feed.waitForExistence(timeout: 10))
            feed.tap()
        } else {
            step = "PairingLink"
            manual.tap()
            let link = app.secureTextFields["pair.link"]
            try require(link.waitForExistence(timeout: 10))
            try require(preview.waitForNonExistence(timeout: 10))
            app.buttons["Cancel"].tap()
            let pasteLink = app.buttons["pair.manual"]
            try require(pasteLink.wait(for: \.isHittable, toEqual: true, timeout: 10))
            pasteLink.tap()
            try require(link.waitForExistence(timeout: 10))
            let paste = app.buttons["fixture.paste"]
            try require(paste.wait(for: \.isHittable, toEqual: true, timeout: 10))
            try require(link.isHittable)
            measureTarget(app.buttons["pair.next"], "pair.next")
            try picture("18 PairingLink")
            step = "Pair"
            paste.tap()
        }
        let session = app.buttons.matching(NSPredicate(
            format: "label CONTAINS %@ AND label CONTAINS %@ AND NOT (label CONTAINS 'Connecting') AND NOT (label CONTAINS 'Offline')",
            "Harbour lights", "Studio"
        )).firstMatch
        try require(session.waitForExistence(timeout: 40))
        try require(session.wait(for: \.isHittable, toEqual: true, timeout: 10))
        try require(!join.exists && !preview.exists)
        try picture("02 Sessions")
        if scan {
            let proof = try await witness(base)
            try require(proof.paired == 1 && proof.sent == 0 && proof.relay)
            try await scrollArchive(session, base: base)
            return
        }
        if scenario == "pictures" || scenario == "pictures-night" {
            try require(black == (scenario == "pictures"))
            try await firstPictures(base: base, session: session)
            return
        }
        try inspectTabs(session: session)
        step = "Message"
        app.buttons["chats"].tap()
        try require(session.wait(for: \.isHittable, toEqual: true, timeout: 10))
        session.tap()
        let field = app.descendants(matching: .any)["message"]
        try require(field.waitForExistence(timeout: 12))
        field.tap()
        field.typeText("say Back at the gate")
        try require(app.buttons["send"].wait(for: \.isEnabled, toEqual: true, timeout: 10))
        try draft("say Back at the gate")
        try picture("03 Message")
        step = "Reply"
        print("NOVA_SENT_AT \(Date().timeIntervalSince1970)")
        app.buttons["send"].tap()
        let response = words("Back at the gate", live: false)
        try require(response.waitForExistence(timeout: 20))
        try require(response.isHittable)
        try picture("04 Reply")

        // Count turns on the other side while the encrypted connection is still alive.
        let proof = try await witness(base)
        try require(proof.paired == 1)
        try require(proof.sent == 1)
        try require(proof.relay)
        try require(proof.up > 0)
        try require(proof.down > 0)
        print("Host saw \(proof.paired) pairing, \(proof.sent) turn, relay \(proof.relay), up \(proof.up), down \(proof.down).")

        step = "Stream"
        field.tap()
        field.typeText("Check the beacon")
        app.buttons["send"].tap()
        try require(words("The beacon", live: true).waitForExistence(timeout: 20))
        try require(words("The beacon", live: true).isHittable)
        try picture("05 Stream")
        step = "Permission"
        try await post("continue", on: base)
        try require(words("The beacon is offline.").waitForExistence(timeout: 20))
        let allow = app.buttons["Allow"]
        try require(allow.waitForExistence(timeout: 20))
        try reveal(allow, in: app.scrollViews.firstMatch, towardTop: true)
        try picture("06 Permission")
        allow.tap()
        try require(words("Heard Allow").waitForExistence(timeout: 20))

        step = "Steer"
        field.tap()
        field.typeText("Try the east pier")
        let steer = app.buttons["steer"]
        try require(steer.waitForExistence(timeout: 10))
        try draft("Try the east pier")
        try require(steer.isHittable)
        try require(field.frame.maxY <= steer.frame.minY + 1)
        try picture("07 Steer")
        step = "Stopped"
        steer.tap()
        try require(words("And: Try the east pier").waitForExistence(timeout: 20))
        let stop = app.buttons["stop"]
        try require(stop.waitForExistence(timeout: 10))
        print("NOVA_SENT_AT \(Date().timeIntervalSince1970)")
        stop.tap()
        try require(stop.waitForNonExistence(timeout: 20))
        try require(app.staticTexts["You stopped it."].waitForExistence(timeout: 10))
        try picture("08 Stopped")
        let actions = try await witness(base)
        try require(actions.sent == 2)
        try require(actions.allowed == 1)
        try require(actions.steered == 1)
        try require(actions.stopped == 1)

        step = "Offline"
        try await post("pause", on: base)
        let offline = app.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", "Offline")).firstMatch
        try require(offline.waitForExistence(timeout: 40))
        field.tap()
        field.typeText("Check again")
        app.buttons["send"].tap()
        let queued = app.descendants(matching: .any).matching(
            NSPredicate(format: "identifier BEGINSWITH 'sent.' AND label == %@", "Check again")
        ).firstMatch
        try require(queued.waitForExistence(timeout: 10))
        try require(offline.exists && queued.isHittable)
        try picture("09 Offline")
        let paused = try await witness(base)
        try require(paused.sent == 2)
        step = "Reconnected"
        try await post("resume", on: base)
        try require(words("The light is back.", live: false).waitForExistence(timeout: 40))
        // Inspect the active connection while the callback is fresh, before
        // waiting for accessibility snapshots and saving an image.
        let ended = try await reconnectedWitness(base)
        try require(ended.sent == 3)
        try require(ended.paired == 1)
        try require(ended.relay && ended.up > 0 && ended.down > 0)
        try require(offline.waitForNonExistence(timeout: 10))
        let lastReply = words("The light is back.", live: false)
        try require(lastReply.frame.maxY <= field.frame.minY)
        try require(lastReply.isHittable)
        try picture("10 Reconnected")
        let afterPicture = try await witness(base)
        try require(afterPicture.sent == ended.sent && afterPicture.paired == ended.paired)
        try require(afterPicture.allowed == ended.allowed && afterPicture.steered == ended.steered)
        try require(afterPicture.stopped == ended.stopped)

        step = "New"
        app.navigationBars.buttons.element(boundBy: 0).tap()
        let newSession = app.buttons["newSession"]
        try require(newSession.waitForExistence(timeout: 10))
        newSession.tap()
        try newChat()
        try require(field.waitForExistence(timeout: 10))
        field.tap()
        field.typeText("Check the tide")
        try require(app.buttons["send"].wait(for: \.isEnabled, toEqual: true, timeout: 10))
        try draft("Check the tide")
        try picture("11 New")
        app.buttons["send"].tap()
        try require(words("High tide at noon.", live: false).waitForExistence(timeout: 20))
        app.navigationBars.buttons.element(boundBy: 0).tap()
        try require(newSession.waitForExistence(timeout: 10))

        step = "Home"
        // A different session on the computer needs permission while the phone stays on Home.
        try await post("permission", on: base)
        let homeAllow = app.buttons["home.allow"]
        try require(homeAllow.waitForExistence(timeout: 20))
        try revealHome(homeAllow)
        let list = app.collectionViews.firstMatch
        try require(list.frame.maxY <= newSession.frame.minY)
        let deny = app.buttons["home.do not allow"]
        try require(deny.wait(for: \.isHittable, toEqual: true, timeout: 10))
        measureTarget(homeAllow, "home.allow")
        measureTarget(deny, "home.do not allow")
        let target = homeAllow.frame
        try require(!target.intersects(deny.frame))
        let bounds = list.frame
        try require(bounds.contains(CGPoint(x: target.midX, y: target.midY)))
        try picture("12 Home")
        let center = CGVector(dx: target.midX - bounds.minX, dy: target.midY - bounds.minY)
        print("NOVA_SENT_AT \(Date().timeIntervalSince1970)")
        list.coordinate(withNormalizedOffset: .zero).withOffset(center).tap()
        try require(homeAllow.waitForNonExistence(timeout: 20))
        try require(newSession.exists)
        step = "Inbox"
        app.buttons["inbox"].tap()
        let card = app.buttons["inbox.row"].firstMatch
        try require(card.waitForExistence(timeout: 20))
        if card.value as? String == "Collapsed" { card.tap() }
        let primary = app.buttons["inbox.action"].firstMatch
        try require(primary.waitForExistence(timeout: 12))
        let inboxList = app.collectionViews.firstMatch
        try reveal(primary, in: inboxList)
        try require(primary.label.contains("Go on"))
        try picture("13 Inbox")
        step = "Cleared"
        try reveal(card, in: inboxList, towardTop: true)
        card.press(forDuration: 0.8)
        let clear = app.buttons.matching(NSPredicate(format: "label == %@", "Clear")).firstMatch
        try require(clear.waitForExistence(timeout: 5))
        clear.tap()
        // The engine offers Undo for five seconds. Inspect it before XCTest
        // spends that interval collecting diagnostics for an absent dialog.
        let undo = app.buttons["Undo"]
        let confirm = app.buttons["inbox.confirm"]
        if !undo.exists && confirm.exists { confirm.tap() }
        try require(undo.exists || undo.waitForExistence(timeout: 10))
        try require(undo.isHittable)
        try picture("14 Cleared")
        try require(card.waitForNonExistence(timeout: 15))
        let final = try await reconnectedWitness(base)
        try require(final.allowed == 2)
        try require(final.sent == 5)
        try require(final.paired == 1)
        try require(final.relay)

        step = "Sessions"
        app.buttons["chats"].tap()
        try require(newSession.waitForExistence(timeout: 10))
        try await post("day", on: base)
        try revealHome(homeAllow, towardTop: true)
        try require(homeAllow.waitForExistence(timeout: 20))
        let map = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "Harbour map")).firstMatch
        try require(map.waitForExistence(timeout: 10))
        try picture("15 Sessions")
        step = "Changes"
        let dock = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "Dock colours")).firstMatch
        try revealHome(dock)
        dock.tap()
        let changes = app.buttons["Changes"]
        try require(changes.waitForExistence(timeout: 15))
        changes.tap()
        try require(app.navigationBars["Changes"].waitForExistence(timeout: 10))
        try picture("16 Changes")

        guard measure else { return }
        step = "Logbook"
        app.buttons["Done"].tap()
        try require(field.waitForExistence(timeout: 10))
        field.tap()
        field.typeText("Read the logbook")
        app.buttons["send"].tap()
        // Keep accessibility snapshots out of both 16-second windows and the calibration pause.
        try await Task.sleep(for: .seconds(42))
        let end = app.staticTexts["All harbour checks are complete and the log is closed."]
        // Keep the failed assertion and evidence even if a scroll regression
        // leaves the last line outside the viewport. Still measure cold starts.
        var logFailure: Error?
        do {
            try require(end.waitForExistence(timeout: 45))
            try require(stop.waitForNonExistence(timeout: 10))
            try require(end.isHittable)
            try require(end.frame.maxY <= field.frame.minY)
            try picture("17 Logbook")
        } catch {
            logFailure = error
            attach("21 LogbookFailure")
        }
        step = "ColdStart"
        try await coldStarts(base)
        if let logFailure {
            step = "Logbook"
            throw logFailure
        }
    }
}
