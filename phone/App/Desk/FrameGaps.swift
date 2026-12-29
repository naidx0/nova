#if DEBUG
/// Display-link timestamp gaps, not GPU presentation times. Measure against the
/// previous callback's scheduled cadence, without assuming 60 or 120 Hz.
struct FrameGaps: Encodable {
    private(set) var frames = 0
    private(set) var missed = 0
    private(set) var longestGapMS = 0.0
    private(set) var elapsedMS = 0.0
    private(set) var cadenceHz = 0.0
    private var previous: Double?
    private var period = 0.0

    private enum CodingKeys: CodingKey {
        case frames, missed, longestGapMS, elapsedMS, cadenceHz
    }

    mutating func tick(at time: Double, next: Double) {
        guard time.isFinite, next.isFinite, next > time else { return }
        if let previous {
            let gap = time - previous
            guard gap > 0 else { return }
            frames += 1
            missed += max(0, Int((gap / period).rounded()) - 1)
            longestGapMS = max(longestGapMS, gap * 1000)
            elapsedMS += gap * 1000
        } else {
            cadenceHz = 1 / (next - time)
        }
        previous = time
        period = next - time
    }
}
#endif
