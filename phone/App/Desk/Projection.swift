import Foundation

/// Rust omits what the phone already has. A null, unlike a missing field, closes the old selection.
enum Change<Value: Decodable & Sendable>: Decodable, Sendable {
    case same, set(Value?)

    init(from decoder: Decoder) throws {
        self = .set(try Value?(from: decoder))
    }
}

extension KeyedDecodingContainer {
    func decode<T>(_ type: Change<T>.Type, forKey key: Key) throws -> Change<T> {
        guard contains(key) else { return .same }
        return .set(try decodeIfPresent(T.self, forKey: key))
    }
}

struct DeskFrame: Decodable, Sendable {
    let ack: UInt64
    let full, goes, preview: Bool?
    let paired, pairing: Bool
    let note: String?
    let copy: PictureReply?
    let view: DeskChanges
}

struct DeskChanges: Decodable, Sendable {
    let permissionReceipt: Change<PermissionReceipt>
    let threads: [Session]?
    let needs: [HomeQuestion]?
    let limits: [PlanLimit]?
    let inbox: Change<InboxState>
    let places: Change<WorkPlaces>
    let choosing: Change<ModelChoices>
    let asksWho: Bool?
    let computers: [Computer]?
    let reach: String?
    let saved: Bool?
    let current, nova: Change<String>
    let model: Change<[String]>
    let running, older, owner: Bool?
    let draft: String?
    let attachments, uploading: [String]?
    let rows: RowChange?
}

struct Session: Decodable, Identifiable, Sendable {
    let id, name, state: String
    let computer, reach, line, project, helpers, stands, agent: String?
    let new, pinned, settled, laptop, canManage: Bool?
    let then, since: Int64?

    var settleAction: DeskCommand? {
        guard canManage == true, let settled else { return nil }
        return .init(action: .settle, thread: id, settled: !settled)
    }

    var connectionLabel: String? {
        switch reach {
        case "Away": "Offline"
        case "Connecting": "Connecting"
        default: nil
        }
    }
}

struct Computer: Decodable, Identifiable, Sendable {
    let n: Int
    let name, words, reach: String
    let laptop: Bool?

    static func symbol(laptop: Bool?) -> String {
        laptop == true ? "laptopcomputer" : "desktopcomputer"
    }

    var id: Int { n }
}

struct RowChange: Decodable, Sendable {
    let from, gone: Int
    let fresh: [TalkRow]

    private enum CodingKeys: String, CodingKey { case from, gone, fresh }
    private static let markup = CharacterSet(charactersIn: "#*-_`[<~|\\\r")

    init(from decoder: Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        from = try values.decode(Int.self, forKey: .from)
        gone = try values.decode(Int.self, forKey: .gone)
        var rows = try values.decode([TalkRow].self, forKey: .fresh)
        // The bridge decodes on its worker. Finish the plain text layout here
        // so the final display callback need not rescan thousands of words.
        for index in rows.indices {
            guard rows[index].md == true, rows[index].live == false,
                  let text = rows[index].text, text.contains("\n"),
                  text.rangeOfCharacter(from: Self.markup) == nil else { continue }
            rows[index].paragraphs = text.utf8.split(separator: 10).map { String(decoding: $0, as: UTF8.self) }
        }
        fresh = rows
    }

    func range(in count: Int) throws -> Range<Int> {
        guard from >= 0, from <= count, gone >= 0, gone <= count - from else {
            throw DecodingError.dataCorrupted(.init(codingPath: [], debugDescription: "Invalid talk update"))
        }
        return from..<(from + gone)
    }
}

struct TalkRow: Decodable, Identifiable, Sendable, Equatable {
    var paragraphs: [String]?
    let id: String
    let text, by, from, note: String?
    let live, md: Bool?
    let ask, why, wants, asked, answer, own: String?
    let many: Bool?
    let choices, notes: [String]?
    let verb, thing, whole, out, line, fold, about, job, result, last: String?
    let open, wrong: Bool?
    let lines: [Int]?
    let again, back, now: Bool?
    let backs: String?
    let changed, bare, opens: Bool?
    let thread, times, sign, name: String?
    let inside: Int?
    let files: [TalkFile]?
    let made: [TalkArtifact]?
    let passed: [TalkPass]?
}

struct HomeQuestion: Decodable, Identifiable, Sendable {
    let thread: String
    let row: TalkRow
    var id: String { thread + ":" + row.id }
}


struct PlanLimit: Decodable, Sendable {
    let provider, name, until: String
    let computer: String?
    let laptop: Bool?
    let percent: Int
}
