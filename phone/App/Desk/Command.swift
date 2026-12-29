import Foundation

/// Only the fields of the selected action go over the bridge. Rust checks every action against the live desk.
struct DeskCommand: Encodable, Sendable {
    enum Action: String, Encodable, Sendable {
        case file, photo, detach, small, look, pair, active, open, new, edit, send, steer, stop, choose, picks, older, unfold, again, now, pin, settle
        case models, model, project, computer, effort
        case olderModels = "older_models"
        case turn, press, reply, ticked, undo
        case stopHome = "stop_home"
        case refreshPlans = "refresh_plans"
        case answerHome = "answer_home"
        case takeBack = "take_back"
    }

    // Read-only requests and focus events have no draft to reconcile.
    var waitsForDraft: Bool {
        switch action {
        case .active, .small, .look, .older: false
        default: true
        }
    }

    let action: Action
    var thread: String?
    var link, digits: String?
    var reading: Bool?
    var text, was, ask, row, item: String?
    var data, name, file: String?
    var request: UInt32?
    var n: Int?
    var step, group: Int?
    var project: String?
    var index: Int?
    var picks: [Int]?
    var pinned, settled: Bool?
    var at, seen: String?
    var button: Int?
    var sure: Bool?
    var just: UInt64?
}
