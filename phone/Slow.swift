// xcrun swift phone/Slow.swift walk.mp4 slow.mp4 <recording-start-epoch> walk.log
// The simulator shares the Mac's clock. PhoneWalk prints NOVA_SENT_AT before
// tapping Send, Stop and Allow. Leave room for recorder startup and XCTest taps.
import Foundation
import AVFoundation

enum FilmError: Error {
    case arguments, missingTaps, missingVideo, outsideRecording, cannotExport, invalidMovie
}

func offsets(start: Double, log: String) throws -> [Double] {
    let times = log.split(whereSeparator: \.isNewline).compactMap { line -> Double? in
        let words = line.split(whereSeparator: \.isWhitespace)
        guard let i = words.firstIndex(of: "NOVA_SENT_AT"), i + 1 < words.count,
              let value = Double(words[i + 1]), value.isFinite else { return nil }
        return value - start
    }
    guard times.count == 3, times == times.sorted(), Set(times).count == 3 else {
        throw FilmError.missingTaps
    }
    return times
}

@available(macOS 15, *)
func film(_ args: [String]) async throws {
    guard args.count == 5, let start = Double(args[3]), start.isFinite else { throw FilmError.arguments }
    let times = try offsets(start: start, log: String(contentsOfFile: args[4], encoding: .utf8))
    let source = AVURLAsset(url: URL(fileURLWithPath: args[1]))
    let destination = URL(fileURLWithPath: args[2])
    let edit = AVMutableComposition()
    guard let video = try await source.loadTracks(withMediaType: .video).first,
          let track = edit.addMutableTrack(withMediaType: .video, preferredTrackID: kCMPersistentTrackID_Invalid)
    else { throw FilmError.missingVideo }
    track.preferredTransform = try await video.load(.preferredTransform)
    let available = try await video.load(.timeRange)
    let length = CMTime(seconds: 3, preferredTimescale: 600)
    for seconds in times {
        let from = CMTime(seconds: seconds - 1, preferredTimescale: 600)
        let clip = CMTimeRange(start: from, duration: length)
        guard from >= available.start, clip.end <= available.end else {
            throw FilmError.outsideRecording
        }
        try track.insertTimeRange(clip, of: video, at: edit.duration)
        print("Walk at \(from.seconds)s through \(clip.end.seconds)s")
    }
    let expected = CMTimeMultiply(length, multiplier: 8 * Int32(times.count))
    track.scaleTimeRange(CMTimeRange(start: .zero, duration: edit.duration), toDuration: expected)
    guard let exporter = AVAssetExportSession(asset: edit, presetName: AVAssetExportPreset1280x720) else {
        throw FilmError.cannotExport
    }
    let limit: Int64 = 39 * 1024 * 1024
    exporter.fileLengthLimit = limit
    try await exporter.export(to: destination, as: .mp4)
    let bytes = try destination.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0
    let duration = try await AVURLAsset(url: destination).load(.duration)
    guard bytes > 0, Int64(bytes) <= limit, abs(duration.seconds - expected.seconds) < 0.25 else {
        throw FilmError.invalidMovie
    }
    print("Eight times slower, \(duration.seconds)s, \(bytes) bytes")
}

do {
    guard #available(macOS 15, *) else { throw FilmError.cannotExport }
    try await film(CommandLine.arguments)
} catch {
    print("Slow movie failed. \(error)")
    exit(1)
}
