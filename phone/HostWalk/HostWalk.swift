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
    }

    private enum Failure: Error {
        case control, invitation, pairing, list, open, send, reply, witness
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
