#if NOVA_WALK && targetEnvironment(simulator)
import Darwin
import UIKit
import QuartzCore

/// Test process only. Record actual scrolling of the full encrypted transcript.
/// No text, addresses or row identifiers are written to the measurements.
@MainActor
final class ArchiveProbe: NSObject {
    private static let instance = ArchiveProbe()
    private var link: CADisplayLink?
    private var frames = ScrollFrames()
    private var origin: CGFloat = 0
    private var distance: CGFloat = 0
    private var gestures = 0

    static func start(rows: [TalkRow], offset: CGFloat) {
        guard rows.count >= 2_000, ProcessInfo.processInfo.environment["NOVA_SCROLL"] == "1" else { return }
        let probe = instance
        guard probe.link == nil else { return }
        // Include work before the first display callback. Use the same
        // monotonic clock in both places, since link.timestamp can predate the drag.
        probe.frames.start(display: CACurrentMediaTime(), cpu: clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID))
        probe.origin = offset
        let link = CADisplayLink(target: probe, selector: #selector(tick(_:)))
        probe.link = link
        link.add(to: .main, forMode: .common)
    }

    @objc private func tick(_ link: CADisplayLink) {
        frames.tick(display: CACurrentMediaTime(), cpu: clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID))
    }

    static func stop(rows: [TalkRow], offset: CGFloat) {
        let probe = instance
        guard let link = probe.link else { return }
        link.invalidate()
        probe.link = nil
        probe.frames.pause()
        probe.gestures += 1
        probe.distance += abs(probe.origin - offset)
        // Validate the loaded transcript outside the drag interval.
        let messages = rows.lazy.filter { $0.text != nil && ($0.by == "you" || ($0.md == true && $0.live == false)) }
        let result = [
            "messages": Double(Set(messages.map(\.id)).count),
            "gestures": Double(probe.gestures),
            "points": Double(probe.distance),
            "frames": Double(probe.frames.count),
            "mainThreadCPUP95MS": probe.frames.workP95,
            "displayIntervalP95MS": probe.frames.intervalP95,
            "maxIntervalMS": probe.frames.maxInterval
        ]
        try? JSONEncoder().encode(result).write(to: URL.documentsDirectory.appending(path: "scroll.json"), options: .atomic)
    }
}
#endif
