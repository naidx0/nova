import Foundation
#if os(iOS)
import PhotosUI
import SwiftUI
#endif

enum AttachmentSource {
    #if os(iOS)
    case photo(PhotosPickerItem)
    #endif
    case file(URL)
}

struct AttachmentDestination: Equatable, Sendable {
    let thread: String
    let revision: UInt64
}

/// A picker result belongs to the conversation that presented the picker.
/// Retrying the very same URL or photo must still start a distinct operation.
struct AttachmentPreparation<Source> {
    struct Job {
        let id = UUID()
        let thread: String
        let source: Source
    }

    private(set) var pending: Job?
    var busy: Bool { pending != nil }

    mutating func begin(_ source: Source, for destination: String?, current: String?) {
        guard !busy, let destination, destination == current else { return }
        pending = Job(thread: destination, source: source)
    }

    func accepts(_ job: Job, current: String?) -> Bool {
        job.id == pending?.id && job.thread == current
    }

    mutating func finish(_ job: Job) {
        if job.id == pending?.id { pending = nil }
    }

    mutating func cancel() {
        pending = nil
    }
}
