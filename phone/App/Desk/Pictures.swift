import Foundation

struct PictureReply: Decodable, Sendable {
    let thread, row, file: String
    let request: UInt32
    let picture, says: String?
}

/// Only deliver a reply to the visible row that requested it. Don't hold image bytes in the desk.
@MainActor
final class PictureRequests {
    private var serial: UInt32 = 0
    private var pending: [UInt32: (String, String, (PictureReply?) -> Void)] = [:]

    func request(row: String, file: String, desk: PhoneDesk, full: Bool = false,
                 receive: @escaping (PictureReply?) -> Void) -> UInt32? {
        guard let thread = desk.current else { return nil }
        serial &+= 1
        guard desk.press(.init(action: full ? .look : .small, thread: thread, row: row, file: file, request: serial))
        else { return nil }
        pending[serial] = (row, file, receive)
        return serial
    }

    func deliver(_ reply: PictureReply) {
        guard let (row, file, receive) = pending[reply.request], row == reply.row, file == reply.file else { return }
        pending.removeValue(forKey: reply.request)
        receive(reply)
    }

    func cancel(_ number: UInt32) { pending.removeValue(forKey: number) }

    func reset() {
        let outstanding = pending.values
        pending.removeAll()
        for (_, _, receive) in outstanding { receive(nil) }
    }
}
