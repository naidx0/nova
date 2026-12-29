// Split a simulator recording without re-encoding. Keep both parts private
// until both fit the per-file publishing limit.
import AVFoundation
import Foundation

enum SplitError: Error {
    case arguments, cannotExport, invalidDuration, cannotFitTwoParts
}

@available(macOS 15, *)
func split(_ args: [String]) async throws {
    guard args.count == 4, let limit = Int(args[3]), limit > 0 else { throw SplitError.arguments }
    let input = URL(fileURLWithPath: args[1])
    let output = URL(fileURLWithPath: args[2], isDirectory: true)
    let source = AVURLAsset(url: input)
    let duration = try await source.load(.duration)
    guard duration.seconds.isFinite, duration.seconds > 0 else { throw SplitError.invalidDuration }
    let fm = FileManager.default
    let staging = input.deletingLastPathComponent().appendingPathComponent(UUID().uuidString)
    try fm.createDirectory(at: staging, withIntermediateDirectories: false)
    defer { try? fm.removeItem(at: staging) }

    // A long still frame costs fewer bytes than a scrolling screen. If the
    // midpoint misses, bisect toward the larger half until both parts fit.
    var low = 0.0
    var high = duration.seconds
    for _ in 0..<8 {
        let middle = CMTime(seconds: (low + high) / 2, preferredTimescale: duration.timescale)
        let ranges = [CMTimeRange(start: .zero, end: middle), CMTimeRange(start: middle, end: duration)]
        var sizes = [Int]()
        var parts = [URL]()
        for (index, range) in ranges.enumerated() {
            guard let export = AVAssetExportSession(asset: source, presetName: AVAssetExportPresetPassthrough)
            else { throw SplitError.cannotExport }
            let url = staging.appendingPathComponent("walk-\(index + 1).mp4")
            export.timeRange = range
            try await export.export(to: url, as: .mp4)
            let bytes = try url.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0
            let actual = try await AVURLAsset(url: url).load(.duration)
            guard bytes > 0, abs(actual.seconds - range.duration.seconds) < 0.25 else {
                throw SplitError.invalidDuration
            }
            sizes.append(bytes)
            parts.append(url)
        }
        if sizes.allSatisfy({ $0 <= limit }) {
            for part in parts {
                try fm.moveItem(at: part, to: output.appendingPathComponent(part.lastPathComponent))
            }
            print("Split at \(middle.seconds)s, \(sizes) bytes")
            return
        }
        for part in parts { try fm.removeItem(at: part) }
        if sizes[0] > limit { high = middle.seconds } else { low = middle.seconds }
    }
    throw SplitError.cannotFitTwoParts
}

do {
    guard #available(macOS 15, *) else { throw SplitError.cannotExport }
    try await split(CommandLine.arguments)
} catch {
    print("Recording split failed. \(error)")
    exit(1)
}
