import UIKit
import QuartzCore

/// Rust already coalesces updates until the current projection is acknowledged.
/// Release that slot once per display refresh during streaming.
@MainActor
final class DisplayAck: NSObject {
    private let earliest: CFTimeInterval
    private let acknowledge: @MainActor () -> Void

    private init(earliest: CFTimeInterval, _ acknowledge: @escaping @MainActor () -> Void) {
        self.earliest = earliest
        self.acknowledge = acknowledge
    }

    static func once(afterAppearance: Bool = false, _ acknowledge: @escaping @MainActor () -> Void) {
        let target = DisplayAck(earliest: afterAppearance ? CACurrentMediaTime() : 0, acknowledge)
        let link = CADisplayLink(target: target, selector: #selector(fire(_:)))
        link.add(to: .main, forMode: .common)
    }

    @objc private func fire(_ link: CADisplayLink) {
        // During startup the first callback can describe the previous frame.
        guard link.timestamp >= earliest else { return }
        link.invalidate()
        acknowledge()
    }
}
