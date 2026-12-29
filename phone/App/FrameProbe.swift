#if NOVA_WALK && targetEnvironment(simulator)
import UIKit
import QuartzCore

/// Opt-in simulator diagnostics. Store timings and counts only. The display link
/// measures the opportunity to draw, not whether a compositor presented pixels.
@MainActor
final class FrameProbe: NSObject {
    private struct Report: Encodable {
        var build = Bundle.main.object(forInfoDictionaryKey: "NovaBuildConfiguration") as? String
        var stagesMS: [String: Double] = [:]
        var swiftEntryToProbeMS = 0.0
        var emptyFrameMS: Double?
        var firstFrameRatio: Double?
        var firstFrameMS: Double?
        var launchToFrameMS: Double?
        var words = 0
        var liveUpdates = 0
        var finishedRowRedraws = 0
        var closedBlockRedraws = 0
        var closedBlocksRendered = 0
        var closedDuringStream = 0
        var finishBlockBodies = 0
        var finishBlockRedraws = 0
        var finishRowRedraws = 0
        var stream: FrameGaps?
        var idle: FrameGaps?
        var interactions = [String: InteractionFrames]()
        var control: FrameGaps?
        var answerFinishedMS: Double?
    }

    private static var active: FrameProbe?
    private let startTime = CACurrentMediaTime()
    private let output: URL = {
        let samples = ["empty-0", "empty-1", "empty-2", "empty-3", "paired-1", "paired-2", "paired-3"]
        let name = ProcessInfo.processInfo.environment["NOVA_START_SAMPLE"] ?? ""
        return URL.documentsDirectory.appending(path: samples.contains(name) ? name + ".json" : "frame-probe.json")
    }()
    private var visibleAt: Double?
    private var baselineReady: ((Double) -> Void)?

    static var measuringEmpty: Bool {
        active != nil && ProcessInfo.processInfo.environment["NOVA_EMPTY"] == "1"
    }

    static func stage(_ name: StaticString) {
        guard let probe = active else { return }
        let key = name.description
        if probe.report.stagesMS[key] == nil {
            probe.report.stagesMS[key] = (CACurrentMediaTime() - probe.startTime) * 1000
            if key == "FirstCoreResponse", probe.report.firstFrameMS != nil { probe.save() }
        }
    }

    private var priorTick: (Double, Double)?
    private var report = Report()
    private var rowID: String?
    private var stream = FrameGaps()
    private var idle = FrameGaps()
    private var control = FrameGaps()
    private let sampleMS = 16_000.0
    private var tailFrames = 0

    static func start(entry: Double) {
        guard active == nil, ProcessInfo.processInfo.environment["NOVA_METRICS"] == "1" else { return }
        let probe = FrameProbe()
        probe.report.swiftEntryToProbeMS = (probe.startTime - entry) * 1000
        active = probe
        if let value = ProcessInfo.processInfo.environment["NOVA_EMPTY_FRAME_MS"],
           let milliseconds = Double(value), milliseconds.isFinite && milliseconds > 0 {
            probe.report.emptyFrameMS = milliseconds
        }
        // An interrupted launch must never leave the last run's evidence in place.
        probe.save()
    }

    static func visible(baselineReady: ((Double) -> Void)? = nil) {
        guard let probe = active, probe.visibleAt == nil else { return }
        probe.visibleAt = CACurrentMediaTime()
        probe.baselineReady = baselineReady
        Startup.mark("ContentAppeared")
        let link = CADisplayLink(target: probe, selector: #selector(tick(_:)))
        if let scene = UIApplication.shared.connectedScenes.compactMap({ $0 as? UIWindowScene }).first {
            let hz = Float(scene.screen.maximumFramesPerSecond)
            link.preferredFrameRateRange = CAFrameRateRange(minimum: hz, maximum: hz, preferred: hz)
        }
        link.add(to: .main, forMode: .common)
        if baselineReady == nil {
            NotificationCenter.default.addObserver(probe, selector: #selector(keyboardWillShow(_:)),
                                                   name: UIResponder.keyboardWillShowNotification, object: nil)
        }
    }

    enum Interaction: String, CaseIterable { case keyboard, enterChat, leaveChat, finish }

    @objc private func keyboardWillShow(_ notification: Notification) {
        Self.begin(.keyboard)
    }

    static func begin(_ event: Interaction) {
        guard let probe = active, probe.priorTick != nil, probe.report.stream == nil else { return }
        probe.report.interactions[event.rawValue, default: InteractionFrames()]
            .begin(at: CACurrentMediaTime(), prior: probe.priorTick)
    }

    // Count SwiftUI body evaluations, independently of the display-link clock.
    // IDs stay in memory. Only the aggregate counters are exported.
    private var finished = Set<String>()
    private var blocks = StreamBlockCounts()

    static func rendered(_ row: TalkRow) {
        guard let probe = active, row.live != true, probe.report.stream == nil else { return }
        if !probe.finished.insert(row.id).inserted && probe.rowID != nil {
            probe.report.finishedRowRedraws += 1
            if probe.tailFrames > 0 { probe.report.finishRowRedraws += 1 }
        }
    }

    static func renderedBlock(_ id: String, _ index: Int) {
        guard let probe = active, probe.rowID == id, probe.report.stream == nil else { return }
        probe.blocks.render(index)
    }

    static func measure<T>(_ work: FrameGaps.Work, _ operation: () -> T) -> T {
        let start = CACurrentMediaTime()
        defer { record(work, since: start) }
        return operation()
    }

    static func record(_ work: FrameGaps.Work, since start: Double) {
        guard let probe = active, probe.rowID != nil else { return }
        if probe.report.stream == nil {
            probe.stream.record(work, from: start, to: CACurrentMediaTime())
        } else if probe.report.idle == nil {
            probe.idle.record(work, from: start, to: CACurrentMediaTime())
        }
    }

    static func receive(_ fresh: [TalkRow]) {
        guard let probe = active, probe.tailFrames == 0, probe.report.stream == nil else { return }
        for row in fresh where row.md == true {
            if row.live == true {
                if probe.rowID != row.id {
                    probe.rowID = row.id
                    probe.report.liveUpdates = 0
                    probe.blocks = StreamBlockCounts()
                    probe.report.closedBlocksRendered = 0
                    probe.report.finishedRowRedraws = 0
                    probe.report.closedBlockRedraws = 0
                    probe.stream = FrameGaps()
                    if let (time, next) = probe.priorTick {
                        probe.stream.tick(at: time, next: next)
                    }
                }
                probe.blocks.receive(row.paragraphs ?? [])
                probe.report.liveUpdates += 1
            } else if row.live == false, probe.rowID == row.id {
                // Count once, after streaming has ended. A cached completed answer
                // with no live updates never qualifies as the streaming test.
                let count = row.text.map(FrameGaps.wordCount) ?? 0
                if count >= 10_000 {
                    probe.blocks.receive(row.paragraphs ?? [], finished: true)
                    probe.report.words = count
                    begin(.finish)
                    probe.tailFrames = 2
                    return
                }
                probe.rowID = nil
            }
        }
    }

    @objc private func tick(_ link: CADisplayLink) {
        let time = link.timestamp
        let next = link.targetTimestamp
        priorTick = (time, next)
        for event in Interaction.allCases {
            report.interactions[event.rawValue]?.tick(at: time, next: next)
        }
        if report.firstFrameMS == nil, let visibleAt, time >= visibleAt {
            let now = CACurrentMediaTime()
            let milliseconds = (now - startTime) * 1000
            report.firstFrameMS = milliseconds
            Startup.mark("FirstDisplayCallback")
            if let empty = report.emptyFrameMS {
                report.firstFrameRatio = milliseconds / empty
            }
            let process = ProcessInfo.processInfo
            if let raw = process.environment["NOVA_LAUNCHED_AT"], let launch = Double(raw),
               launch > 0 && launch <= process.systemUptime {
                report.launchToFrameMS = (process.systemUptime - launch) * 1000
            }
            save()
            if let baselineReady {
                link.invalidate()
                self.baselineReady = nil
                baselineReady(milliseconds)
                return
            }
        }

        if report.idle != nil {
            control.tick(at: time, next: next)
            if control.frames == 1 {
                // Deliberately miss multiple display callbacks after the measured run.
                Thread.sleep(forTimeInterval: 0.2)
            } else if control.frames >= 4 {
                report.control = control
                save()
                link.invalidate()
                Self.active = nil
            }
        } else if report.stream != nil {
            // Same screen and cadence, with no stream or injected stall.
            idle.tick(at: time, next: next)
            if idle.elapsedMS >= sampleMS {
                report.idle = idle
                control.tick(at: time, next: next)
            }
        } else if rowID != nil {
            stream.tick(at: time, next: next)
            guard tailFrames > 0 else { return }
            if tailFrames == 2 {
                report.answerFinishedMS = stream.elapsedMS
                tailFrames = 1
            } else if stream.elapsedMS >= sampleMS {
                // Never truncate a slow stream to fit the comparison window.
                report.closedBlocksRendered = blocks.seen
                report.closedDuringStream = blocks.closedDuringStream
                report.closedBlockRedraws = blocks.redraws
                report.finishBlockBodies = blocks.finishBodies
                report.finishBlockRedraws = blocks.finishRedraws
                report.stream = stream
                idle.tick(at: time, next: next)
            }
        }
    }

    private func save() {
        do {
            try JSONEncoder().encode(report).write(to: output, options: .atomic)
        } catch {
            assertionFailure("Unable to write simulator frame measurements.")
        }
    }
}
#endif
