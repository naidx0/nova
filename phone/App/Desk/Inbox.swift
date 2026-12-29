import Foundation

/// Rows arrive in desk order, including folded groups and temporary undo rows.
struct InboxState: Decodable, Sendable {
    let count: [Int]
    let rows: [InboxRow]
}

struct InboxRow: Decodable, Identifiable, Sendable {
    let at: String
    var id: String { at }
    let seen, kind, talk: String?
    let questionThread: String?
    var groupTitle: String? { kind == "Questions of agents" ? "Needs you" : kind }
    let count: Int?
    let open, goes, undo: Bool?
    let just: UInt64?
    let who, what, about, title, chose: String?
    let notice: InboxNotice?
    let card: InboxCard?
    let then: Int64?
    let service: Service?
    struct Service: Decodable, Sendable {
        let key, name: String
    }
    var arrived: Date? {
        guard let stamp = card?.then ?? notice?.then ?? then, stamp > 0 else { return nil }
        return Date(timeIntervalSince1970: Double(stamp) / 1000)
    }
    let conversation: [Entry]?
    struct Entry: Decodable, Sendable, Identifiable {
        let id: Int64
        let who, text: String
        let mine: Bool
    }
    // Mailbox conversations have a desk address distinct from a coding session.
    var tap: DeskCommand { .init(action: .turn, at: at) }

    var heading: String { card?.title ?? notice?.what ?? what ?? title ?? kind ?? "" }
    var actions: [InboxButton] { card?.buttons ?? notice?.answers ?? [] }

    // Layout only. Keep the original button indices, including when a notice points to a talk.
    var choices: [InboxButton] { actions.filter { $0.ticked != nil } }
    var options: [InboxButton] { actions.filter { $0.option == true } }
    private var prominent: Int? {
        guard choices.isEmpty && options.isEmpty else { return nil }
        return actions.firstIndex { $0.main == true && $0.elsewhere != true }
            ?? actions.firstIndex { $0.quiet != true && $0.elsewhere != true }
            ?? actions.indices.first
    }
    var primary: InboxButton? { prominent.map { actions[$0] } }
    var alternative: InboxButton? { actions.first { $0.alternative == true } }
    var secondary: [InboxButton] {
        let front = prominent
        return actions.enumerated().compactMap { index, action in
            index != front && action.ticked == nil && action.option != true && action.alternative != true ? action : nil
        }
    }
}

struct InboxNotice: Decodable, Sendable {
    let then: Int64?
    let who, what, more, place, sign: String
    let runs: Bool
    let answers: [InboxButton]
}

struct InboxCard: Decodable, Sendable {
    let then: Int64?
    let title, from, came: String
    let why, speaks: [String]
    let lines: [Int]?
    let shows: Contents?
    let busy: Bool
    let buttons: [InboxButton]

    struct Contents: Decodable, Sendable {
        let words, command, by: String?
        let answer: [String]?
        let many: [[String?]]?
    }
}

struct InboxButton: Decodable, Sendable {
    let n: Int?
    let words: String
    let note, at, seen, url: String?
    let main, option, alternative, quiet, ticked, final, elsewhere, turns: Bool?
    let writes: [String]?
    var label: String { words == "Take it off this list" ? "Clear" : words }

    /// Keep the exact card revision present when the person began typing or confirming.
    func command(in row: InboxRow, text: String? = nil, confirmed: Bool = false) -> DeskCommand? {
        if turns == true { return .init(action: .turn, at: row.at) }
        guard let n, let revision = seen ?? row.seen else { return nil }
        let target = at ?? row.at
        if writes != nil {
            guard let text else { return nil }
            return .init(action: .reply, text: text, at: target, seen: revision, button: n)
        }
        return .init(action: .press, at: target, seen: revision, button: n, sure: confirmed ? true : nil)
    }
}
