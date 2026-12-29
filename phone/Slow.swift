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
    let source = AVURLAsset(url: URL(fileURLWithPath: args[1]))
    // simctl may take several seconds to start the recorder on a busy runner.
    let created = try await source.load(.creationDate)
    let instant = try await created?.load(.dateValue)
    let times = try offsets(start: instant?.timeIntervalSince1970 ?? start,
                            log: String(contentsOfFile: args[4], encoding: .utf8))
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
    // A simulator film has a variable frame rate. Render a fixed cadence so
    // the last still frame lasts to the end of its scaled time range.
    let render = AVMutableVideoComposition()
    let size = try await video.load(.naturalSize)
    let scale = min(1, 1280 / max(size.width, size.height))
    render.renderSize = CGSize(width: (size.width * scale / 2).rounded() * 2,
                               height: (size.height * scale / 2).rounded() * 2)
    render.frameDuration = CMTime(value: 1, timescale: 30)
    let instruction = AVMutableVideoCompositionInstruction()
    instruction.timeRange = CMTimeRange(start: .zero, duration: expected)
    let layer = AVMutableVideoCompositionLayerInstruction(assetTrack: track)
    layer.setTransform(CGAffineTransform(scaleX: scale, y: scale), at: .zero)
    instruction.layerInstructions = [layer]
    render.instructions = [instruction]
    exporter.videoComposition = render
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
