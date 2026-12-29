import Foundation

/// The widget has no session or question identifiers. Only navigate after unlock.
enum GlanceDestination {
    static let sessions = URL(string: "nova://sessions/")!

    static func matches(_ url: URL) -> Bool {
        url.absoluteString == sessions.absoluteString
    }
}
