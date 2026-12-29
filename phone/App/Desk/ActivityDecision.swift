import Foundation

struct PermissionReceipt: Decodable, Equatable, Sendable {
    let thread, ask: String
    let index: Int
}

/// A press belongs to exactly the question that was displayed. The Rust desk
/// revalidates the question and checks permission before applying the command.
@MainActor
final class ActivityDecision {
    let thread, ask, command: String
    let reference = UUID().uuidString
    private var used = false
    private let expires = ContinuousClock.now.advanced(by: .seconds(180))

    init?(_ desk: PhoneDesk) {
        guard desk.paired, !desk.saved,
              let question = desk.needs.first,
              let ask = question.row.ask, let command = question.row.wants,
              !command.isEmpty, command.utf8.count <= 96, !command.contains(where: \.isNewline),
              question.row.choices?.count == 2,
              desk.threads.first(where: { $0.id == question.thread })?.reach == "Here" else { return nil }
        self.thread = question.thread
        self.ask = ask
        self.command = command
    }

    func submit(on desk: PhoneDesk, allow: Bool) -> Bool {
        guard !used, !desk.locked, ContinuousClock.now < expires,
              let current = ActivityDecision(desk),
              current.thread == thread, current.ask == ask, current.command == command else { return false }
        used = true
        return desk.press(.init(action: .answerHome, thread: thread, ask: ask, picks: [allow ? 0 : 1]))
    }
}

extension Session {
    var activityTitle: String {
        guard let computer, !computer.isEmpty else { return name }
        return computer + ", " + name
    }

    var activityStep: String {
        guard let line, !line.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            return "Working"
        }
        return line
    }
}
