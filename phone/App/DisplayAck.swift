import UIKit
import QuartzCore

/// Rust already coalesces updates until the current projection is acknowledged.
/// Release that slot once per display refresh during streaming.
@MainActor
final class DisplayAck: NSObject {
    private let acknowledge: @MainActor () -> Void

    private init(_ acknowledge: @escaping @MainActor () -> Void) {
        self.acknowledge = acknowledge
    }

    static func once(_ acknowledge: @escaping @MainActor () -> Void) {
        let target = DisplayAck(acknowledge)
        let link = CADisplayLink(target: target, selector: #selector(fire(_:)))
        link.add(to: .main, forMode: .common)
    }

    @objc private func fire(_ link: CADisplayLink) {
        link.invalidate()
        acknowledge()
    }
}
