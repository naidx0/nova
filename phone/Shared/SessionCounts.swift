import Foundation
#if canImport(ActivityKit)
import ActivityKit

struct NovaActivity: ActivityAttributes {
    typealias ContentState = LiveSession
}
#endif

struct LiveSession: Codable, Hashable, Sendable {
    let counts: SessionCounts
    var title, detail, reference, feedback: String?
}

// Only counts are persisted to the shared widget file.
struct SessionCounts: Codable, Hashable, Sendable {
    static let widgetKind = "NovaCounts"
    let working: Int
    let waiting: Int
    let offline: Bool

    var busy: Bool { working > 0 || waiting > 0 }
    var highlight: Int { waiting > 0 ? waiting : working }
    var status: String {
        if waiting > 0 { return "\(waiting) need\(waiting == 1 ? "s" : "") you" }
        return working > 0 ? "\(working) working" : "All quiet"
    }
}

struct CountsSnapshot: Codable, Hashable, Sendable {
    let counts: SessionCounts
    let date: Date

    #if os(iOS)
    private static var file: URL? {
        FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: "group.app.nova.phone")?
            .appending(path: "counts.json")
    }

    static func read() -> Self? {
        guard let file, let data = try? Data(contentsOf: file) else { return nil }
        return try? JSONDecoder().decode(Self.self, from: data)
    }

    static func save(_ snapshot: Self?) throws {
        guard let file else { return }
        if let snapshot {
            let data = try JSONEncoder().encode(snapshot)
            try data.write(to: file, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
        } else if FileManager.default.fileExists(atPath: file.path) {
            try FileManager.default.removeItem(at: file)
        }
    }
    #endif
}
