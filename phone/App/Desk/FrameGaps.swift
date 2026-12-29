#if DEBUG || (NOVA_WALK && targetEnvironment(simulator))
/// Count only the blocks that actually reached SwiftUI. The last live
/// paragraph may close without its text view being evaluated a second time.
/// Keep this transient state out of the measurement file.
struct StreamBlockCounts {
    private var closed = Set<Int>()
    private var current = [String]()
    private var lastOpen: (index: Int, text: String)?
    private var finished = false
    private(set) var redraws = 0
    private(set) var finishBodies = 0
    private(set) var finishRedraws = 0
    var seen: Int { closed.count }

    mutating func receive(_ lines: [String], finished: Bool = false) {
        self.finished = finished
        current = lines
        if let lastOpen, finished || lastOpen.index < lines.count - 1 {
            if lines.indices.contains(lastOpen.index), lines[lastOpen.index] == lastOpen.text {
                closed.insert(lastOpen.index)
            }
            self.lastOpen = nil
        }
    }

    mutating func render(_ index: Int) {
        guard current.indices.contains(index) else { return }
        if finished { finishBodies += 1 }
        if !finished, index == current.count - 1 {
            lastOpen = (index, current[index])
        } else if !closed.insert(index).inserted {
            redraws += 1
            if finished { finishRedraws += 1 }
        }
    }
}

/// Include the callback immediately preceding each event and the first
/// callback past one second. Gaps are never capped to the sample boundary.
struct InteractionFrames: Encodable {
    private(set) var samples = 0
    private(set) var frames = 0
    private(set) var longestGapMS = 0.0
    private var previous: Double?
    private var deadline = 0.0

    private enum CodingKeys: CodingKey { case samples, frames, longestGapMS }

    mutating func begin(at now: Double, prior: (Double, Double)?) {
        samples += 1
        if previous == nil { previous = prior?.0 }
        deadline = now + 1
    }

    mutating func tick(at now: Double, next: Double) {
        guard let then = previous, now > then, next > now else { return }
        longestGapMS = max(longestGapMS, (now - then) * 1000)
        frames += 1
        previous = now < deadline ? now : nil
    }
}

/// Display-link timestamp gaps, not GPU presentation times. Measure against the
/// previous callback's scheduled cadence, without assuming 60 or 120 Hz.
struct FrameGaps: Encodable {
    // Count transitions, without allocating one Substring per streamed word.
    static func wordCount(_ text: String) -> Int {
        var count = 0
        var between = true
        for byte in text.utf8 {
            if byte >= 128 {
                // Preserve Character.isWhitespace semantics for non-ASCII text.
                var total = 0
                var space = true
                for character in text {
                    let next = character.isWhitespace
                    if space && !next { total += 1 }
                    space = next
                }
                return total
            }
            let next = byte == 32 || (9...13).contains(byte)
            if between && !next { count += 1 }
            between = next
        }
        return count
    }

    private(set) var frames = 0
    private(set) var missed = 0
    private(set) var missedPerSecond = [Int]()
    private(set) var longestGapMS = 0.0
    private(set) var longestGapStartMS = 0.0
    private(set) var longestGapWorkMS = [String: Double]()
    private(set) var longestGapUnattributedMS = 0.0
    private(set) var elapsedMS = 0.0
    private(set) var cadenceHz = 0.0
    private var previous: Double?
    private var period = 0.0

    private enum CodingKeys: CodingKey {
        case frames, missed, missedPerSecond, longestGapMS, elapsedMS, cadenceHz
        case longestGapStartMS, longestGapWorkMS, longestGapUnattributedMS
    }

    // Only instrumented main-actor spans are named. These are durations on
    // the wall clock, which can include preemption by the simulator host.
    enum Work: String { case deskUpdate, finishAnswer, readBlocks, inlineText, followTail, glance }
    private var spans: [(work: Work, start: Double, end: Double)] = []

    mutating func record(_ work: Work, from start: Double, to end: Double) {
        if end > start { spans.append((work, start, end)) }
    }

    mutating func tick(at time: Double, next: Double) {
        guard time.isFinite, next.isFinite, next > time else { return }
        if let previous {
            let gap = time - previous
            guard gap > 0 else { return }
            frames += 1
            let lost = max(0, Int((gap / period).rounded()) - 1)
            missed += lost
            // Assign each missed callback to its scheduled time, including
            // gaps that cross a second. Keep zeroes and a final partial second.
            let elapsed = elapsedMS / 1000
            while Double(missedPerSecond.count) < elapsed + gap - 1e-9 {
                missedPerSecond.append(0)
            }
            for offset in 0..<lost {
                let second = Int(elapsed + Double(offset + 1) * period + 1e-9)
                missedPerSecond[second] += 1
            }
            if gap * 1000 > longestGapMS {
                longestGapMS = gap * 1000
                longestGapStartMS = elapsedMS
                longestGapWorkMS.removeAll(keepingCapacity: true)
                longestGapUnattributedMS = longestGapMS
                // Count nested calls once. Inner spans finish first.
                var covered = [Range<Double>]()
                for span in spans {
                    let start = max(previous, span.start)
                    let end = min(time, span.end)
                    guard end > start else { continue }
                    var duration = end - start
                    while let inner = covered.last, inner.lowerBound >= start {
                        duration -= inner.upperBound - inner.lowerBound
                        covered.removeLast()
                    }
                    covered.append(start..<end)
                    let overlap = max(0, duration * 1000)
                    longestGapWorkMS[span.work.rawValue, default: 0] += overlap
                    longestGapUnattributedMS = max(0, longestGapUnattributedMS - overlap)
                }
            }
            elapsedMS += gap * 1000
        } else {
            cadenceHz = 1 / (next - time)
        }
        spans.removeAll { $0.end <= time }
        previous = time
        period = next - time
    }
}
#endif
