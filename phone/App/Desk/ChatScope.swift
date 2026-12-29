import Foundation

/// A local view of the sessions Rust has already authorized and ordered.
struct ChatScope: Equatable {
    var query = ""
    var project: String?
    var computer: String?
    var agent: String?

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
