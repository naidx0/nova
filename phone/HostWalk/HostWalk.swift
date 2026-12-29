import Foundation
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif

/// The same callback boundary and observable model as the app. This cannot test UIKit or Face ID.
@main @MainActor
struct HostWalk {
    private struct Invite: Decodable {
        let relay, link, digits: String
    }

    private struct Proof: Decodable {
        let paired, sent, up, down: Int
        let relay: Bool
        let allowed, steered, stopped: Int
    }

    private enum Failure: Error {
        case model, newSession, home, inbox, clear, day, changes, logbook
        case control, invitation, pairing, list, open, send, reply, witness, stream, permission, steer, stop, offline, reconnect
    }

    private static func read<T: Decodable>(_ url: URL) async throws -> T {
        let config = URLSessionConfiguration.ephemeral
        config.timeoutIntervalForRequest = 8
        let session = URLSession(configuration: config)
        defer { session.invalidateAndCancel() }
        let (data, response) = try await session.data(from: url)
        guard (response as? HTTPURLResponse)?.statusCode == 200 else { throw Failure.control }
        return try JSONDecoder().decode(T.self, from: data)
    }

    private static func wait(_ desk: PhoneDesk, for step: Failure, until ready: () -> Bool) async throws {
        let deadline = ContinuousClock.now + .seconds(40)
        while !ready() {
            guard desk.note == nil, ContinuousClock.now < deadline else { throw step }
            try await Task.sleep(for: .milliseconds(10))
        }
    }

    private static func post(_ base: URL, _ action: String) async throws {
        var request = URLRequest(url: base.appending(path: action))
        request.httpMethod = "POST"
        let (_, response) = try await URLSession.shared.data(for: request)
        guard (response as? HTTPURLResponse)?.statusCode == 200 else { throw Failure.control }
    }

    private static func walk() async throws {
        guard CommandLine.arguments.count == 2, let base = URL(string: CommandLine.arguments[1]),
              base.scheme == "http", base.host == "127.0.0.1", base.port != nil else { throw Failure.control }
        let before: Proof = try await read(base.appending(path: "proof"))
        guard before.paired == 0, before.sent == 0 else { throw Failure.witness }
        let invite: Invite = try await read(base.appending(path: "invite"))
        guard let invitation = Invitation(invite.link), Invitation.accepts(invite.digits),
              let relay = URL(string: invite.relay), relay.scheme == "http",
              relay.host == "127.0.0.1", relay.port != nil else { throw Failure.invitation }

        let core = Core()
        defer { withExtendedLifetime(core) {} }
        try core.start(relay: invite.relay)
        let desk = core.desk
        guard desk.press(.init(action: .pair, link: invitation.link, digits: invite.digits)) else {
            throw Failure.pairing
        }
        try await wait(desk, for: .pairing) { desk.paired && !desk.pairing }
        let target = { desk.threads.first { $0.name == "Harbour lights" && $0.computer == "Studio" } }
        try await wait(desk, for: .list) { target()?.reach == "Here" && !desk.locked }
        guard let thread = target()?.id else { throw Failure.list }
        desk.open(thread)
        try await wait(desk, for: .open) { desk.current == thread && desk.reading && !desk.locked }
        guard desk.press(.init(action: .active, reading: true)) else { throw Failure.open }
        try await wait(desk, for: .open) { !desk.locked }

        guard desk.model == ["GPT-6.3 Astra", "High"] else { throw Failure.model }
        let message = "say Back at the gate"
        desk.edit("say Back")
        desk.edit(message)
        desk.send()
        try await wait(desk, for: .send) {
            desk.text.isEmpty && desk.rows.contains { $0.by == "you" && $0.text == message }
        }
        try await wait(desk, for: .reply) {
            desk.rows.contains { $0.md == true && $0.live == false && $0.text == "Back at the gate" }
        }
        let after: Proof = try await read(base.appending(path: "proof"))
        guard after.paired == 1, after.sent == 1, after.relay, after.up > 0, after.down > 0,
              desk.rows.count(where: { $0.by == "you" && $0.text == message }) == 1 else {
            throw Failure.witness
        }
        print("Swift desk received the reply. Host counted one turn over the private relay (up \(after.up), down \(after.down)).")

        desk.edit("Check the beacon")
        desk.send()
        try await wait(desk, for: .stream) {
            desk.rows.contains { $0.live == true && $0.text == "The beacon" }
        }
        try await post(base, "continue")
        try await wait(desk, for: .permission) {
            desk.rows.contains { $0.text == "The beacon is offline." }
                && desk.rows.contains { $0.ask != nil && $0.wants != nil }
        }
        guard let permission = desk.rows.first(where: { $0.ask != nil }),
              let allow = permission.choices?.firstIndex(of: "Allow"),
              desk.press(.init(action: .choose, thread: thread, ask: permission.ask, index: allow)) else {
            throw Failure.permission
        }
        try await wait(desk, for: .permission) { desk.rows.contains { $0.text == "Heard Allow" } && !desk.locked }
        desk.edit("Try the east pier")
        desk.send(steer: true)
        try await wait(desk, for: .steer) {
            desk.rows.contains { $0.text == "And: Try the east pier" } && !desk.locked
        }
        guard desk.press(.init(action: .stop, thread: thread)) else { throw Failure.stop }
        try await wait(desk, for: .stop) { !desk.running && !desk.locked }
        let actions: Proof = try await read(base.appending(path: "proof"))
        guard actions.sent == 2, actions.allowed == 1, actions.steered == 1, actions.stopped == 1 else {
            throw Failure.witness
        }
        print("Stream grew. Host observed one permission, one steer and one stop.")
        try await post(base, "pause")
        try await wait(desk, for: .offline) { desk.reach == "Away" }
        desk.edit("Check again")
        desk.send()
        try await wait(desk, for: .offline) { desk.rows.contains { $0.by == "you" && $0.text == "Check again" } }
        let paused: Proof = try await read(base.appending(path: "proof"))
        guard paused.sent == 2 else { throw Failure.offline }
        try await post(base, "resume")
        try await wait(desk, for: .reconnect) {
            desk.reach == "Here" && desk.rows.contains { $0.live == false && $0.text == "The light is back." }
        }
        let resumed: Proof = try await read(base.appending(path: "proof"))
        guard resumed.sent == 3, resumed.paired == 1, resumed.relay else { throw Failure.reconnect }
        print("The queued message arrived once on reconnection.")

        desk.path = []
        guard desk.press(.init(action: .new)) else { throw Failure.newSession }
        try await wait(desk, for: .newSession) {
            desk.current != nil && desk.current != thread && desk.reading && !desk.locked
        }
        guard desk.places != nil, desk.rows.isEmpty, !desk.older else { throw Failure.newSession }
        print("New chat opened with a destination and no previous messages.")
        let tide = desk.current
        desk.edit("Check the tide")
        desk.send()
        try await wait(desk, for: .newSession) {
            desk.session?.computer == "Studio" && desk.rows.contains { $0.live == false && $0.text == "High tide at noon." }
        }
        desk.path = []
        guard desk.press(.init(action: .active, reading: false)) else { throw Failure.home }
        try await post(base, "permission")
        try await wait(desk, for: .home) { desk.needs.contains { $0.thread == thread } }
        guard let question = desk.needs.first(where: { $0.thread == thread }),
              let index = question.row.choices?.firstIndex(of: "Allow"),
              desk.current == tide, !desk.reading,
              desk.press(.init(action: .answerHome, thread: thread, ask: question.row.ask, picks: [index])) else {
            throw Failure.home
        }
        try await wait(desk, for: .permission) {
            guard let receipt = desk.permissionReceipt else { return false }
            return receipt.thread == thread && receipt.ask == question.row.ask && receipt.index == index
        }
        try await wait(desk, for: .inbox) {
            desk.needs.isEmpty && desk.inbox?.rows.contains { $0.seen != nil } == true && !desk.locked
        }
        let home: Proof = try await read(base.appending(path: "proof"))
        guard home.allowed == 2, home.sent == 5, desk.current == tide, !desk.reading else { throw Failure.home }
        print("A new session received a reply. Home answered a different session without switching.")

        desk.showInbox()
        guard let row = desk.inbox?.rows.first(where: { $0.seen != nil }) else { throw Failure.inbox }
        if row.card == nil {
            guard desk.press(.init(action: .turn, at: row.at)) else { throw Failure.inbox }
            try await wait(desk, for: .inbox) {
                desk.inbox?.rows.contains { $0.at == row.at && $0.card != nil } == true && !desk.locked
            }
        }
        guard let open = desk.inbox?.rows.first(where: { $0.at == row.at }),
              let clear = open.actions.first(where: { $0.words == "Take it off this list" }),
              let command = clear.command(in: open, confirmed: true), desk.press(command) else { throw Failure.clear }
        try await wait(desk, for: .clear) {
            desk.inbox?.count.first == 0 && desk.inbox?.rows.contains { $0.at == row.at } == false
        }
        print("Cleared the engine failure from the Inbox.")

        desk.path = []
        try await post(base, "day")
        try await wait(desk, for: .day) {
            desk.threads.count == 6 && !desk.needs.isEmpty && desk.workingCount > 0
        }
        guard let dock = desk.threads.first(where: { $0.name == "Dock colours" }) else { throw Failure.day }
        desk.open(dock.id)
        try await wait(desk, for: .changes) {
            desk.current == dock.id && desk.rows.contains { row in
                guard row.md == true, row.live == false, let text = row.text else { return false }
                return ReadingBlock.parse(text).contains { block in
                    guard case .diff(let diff) = block, diff == """
                    --- a/Views/Pier.swift
                    +++ b/Views/Pier.swift
                    @@ -17 +17 @@
                    -let opacity = 0.4
                    +let opacity = 1.0
                    --- a/Tests/PierTests.swift
                    +++ b/Tests/PierTests.swift
                    @@ -23 +23 @@
                    -#expect(opacity == 0.4)
                    +#expect(opacity == 1.0)
                    """ else { return false }
                    let files = ChangeLayout.files(diff)
                    return files.map(\.path) == ["Views/Pier.swift", "Tests/PierTests.swift"]
                        && files.first?.rows.compactMap(\.number) == [17, 17]
                        && files.last?.rows.compactMap(\.number) == [23, 23]
                        && files.map(\.counts) == [[1, 1], [1, 1]]
                }
            }
        }
        print("Six sessions loaded. Read the finished diff from Dock colours.")

        desk.edit("Read the logbook")
        desk.send()
        let page = { desk.rows.first { $0.md == true && $0.text?.hasPrefix("The pier lights") == true } }
        try await wait(desk, for: .logbook) { page()?.live == true }
        guard let partial = page() else { throw Failure.logbook }
        try await wait(desk, for: .logbook) { page()?.live == false }
        guard let final = page(), final.id == partial.id, let answer = final.text,
              answer.count > (partial.text?.count ?? 0),
              answer.hasSuffix("All harbour checks are complete and the log is closed."),
              answer.split(whereSeparator: { $0.isWhitespace }).count == 10_000 else { throw Failure.logbook }
        print("One live answer grew to exactly 10,000 words.")
    }

    static func main() async {
        do {
            try await walk()
        } catch {
            // Decoding and network errors may contain invitation data.
            print("Host walk failed at \(error as? Failure ?? .control).")
            exit(1)
        }
    }
}
