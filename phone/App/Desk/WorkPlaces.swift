/// The shared tab projects these names and addresses together. Keep the address that
/// was actually displayed even if other computers offer projects with the same name.
struct WorkPlaces: Decodable, Sendable {
    let computer, deviceSign: String?
    let project: String
    let computers: [Machine]
    let projects: [Project]

    struct Machine: Decodable, Sendable {
        let n: Int
        let name, words: String

        init(from decoder: Decoder) throws {
            var parts = try decoder.unkeyedContainer()
            n = try parts.decode(Int.self)
            name = try parts.decode(String.self)
            words = try parts.decode(String.self)
        }

        func select(thread: String) -> DeskCommand {
            .init(action: .computer, thread: thread, name: name, n: n)
        }
    }

    struct Project: Decodable, Identifiable, Sendable {
        let id, name: String
        let folder, computer, deviceSign: String?

        func select(thread: String) -> DeskCommand {
            .init(action: .project, thread: thread, project: id)
        }
    }
}

struct ModelChoices: Decodable, Sendable {
    let asks: String?
    let rows: [Row]
    let efforts: [String]
    let effort: Int

    struct Row: Decodable, Sendable {
        let head, more, title, name: String?
        let n, group: Int?
        let on, open: Bool?

        func select(thread: String) -> DeskCommand? {
            if let group { return .init(action: .olderModels, thread: thread, group: group) }
            if let n, let name { return .init(action: .model, thread: thread, name: name, n: n) }
            return nil
        }
    }
}
