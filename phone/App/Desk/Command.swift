import Foundation

/// Only the fields of the selected action go over the bridge. Rust checks every action against the live desk.
struct DeskCommand: Encodable, Sendable {
    enum Action: String, Encodable, Sendable {
        case photo, detach, small, look, pair, active, open, new, edit, send, steer, stop, choose, picks, older, unfold, again, now, pin, settle
        case takeBack = "take_back"
    }

    let action: Action
    var thread: String?
    var link, digits: String?
    var reading: Bool?
    var text, was, ask, row, item: String?
    var data, name, file: String?
    var request: UInt32?
    var n: Int?
    var index: Int?
    var picks: [Int]?
    var pinned, settled: Bool?
}
