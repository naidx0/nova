import Foundation

/// A local view of the sessions Rust has already authorized and ordered.
struct ChatScope: Equatable {
    var query = ""
    var project: String?
    var computer: String?
    var agent: String?

    // The read-only startup list and the live list use the same order.
    static func ordered(_ rows: [Session]) -> [Session] {
        let priority = ["asks", "working", "fresh"]
        return priority.flatMap { state in rows.filter { $0.state == state } }
            + rows.filter { !priority.contains($0.state) }
    }

    func hasFilters(for rows: [Session]) -> Bool {
        if project != nil || computer != nil || agent != nil { return true }
        for key in [\Session.project, \Session.computer, \Session.agent] {
            var first: String?
            for row in rows {
                guard let value = row[keyPath: key], !value.isEmpty else { continue }
                if let first, value != first { return true }
                first = value
            }
        }
        return false
    }

    func filter(_ rows: [Session]) -> [Session] {
        let term = query.trimmingCharacters(in: .whitespacesAndNewlines)
        return rows.filter { row in
            if let project, project != row.project { return false }
            if let computer, computer != row.computer { return false }
            if let agent, agent != row.agent { return false }
            if term.isEmpty { return true }
            return [row.name, row.computer, row.project, row.line, row.agent]
                .compactMap { $0 }
                .contains { $0.localizedStandardContains(term) }
        }
    }
}

/// Keep the dock and title in the same state. Ignore tiny scroll reversals
/// and the inset change while the navigation bar is resizing.
enum ListPosition: Equatable {
    case top, nearTop, scrolled

    init(distance: CGFloat) {
        self = distance < 8 ? .top : (distance > 40 ? .scrolled : .nearTop)
    }

    func compact(previous: Bool) -> Bool {
        self == .nearTop ? previous : self == .scrolled
    }
}
