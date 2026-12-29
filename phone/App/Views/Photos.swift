import SwiftUI
import PhotosUI
import ImageIO
import UniformTypeIdentifiers

struct PhotoButton: View {
    let desk: PhoneDesk

    @State private var pickingPhoto = false
    @State private var pickingFile = false
    @State private var destination: AttachmentDestination?

    // Set the gate as soon as the selection lands, before the asynchronous
    // task starts. Dismissing either picker without selecting starts no work.
    private var selection: Binding<PhotosPickerItem?> {
        Binding(get: {
            if case .photo(let item) = desk.preparation.pending?.source { return item }
            return nil
        }, set: { [destination] item in
            if let item {
                desk.prepare(.photo(item), at: destination)
            }
        })
    }

    var body: some View {
        Menu {
            Button("Photo", systemImage: "photo") {
                destination = desk.attachmentDestination
                pickingPhoto = true
            }
            Button("File", systemImage: "doc") {
                destination = desk.attachmentDestination
                pickingFile = true
            }
        } label: {
            Label("Attach", systemImage: "plus")
                .labelStyle(.iconOnly)
                .frame(minWidth: 44, minHeight: 44)
        }
        .buttonStyle(.plain)
        .buttonBorderShape(.circle)
        .accessibilityIdentifier("attach")
        .disabled(desk.locked || desk.preparation.busy || desk.attachmentDestination == nil)
        .photosPicker(isPresented: $pickingPhoto, selection: selection, matching: .images)
        .fileImporter(isPresented: $pickingFile, allowedContentTypes: [.data]) { [destination] result in
            Task { @MainActor in
                guard let destination, destination == desk.attachmentDestination else { return }
                switch result {
                case .success(let url):
                    desk.prepare(.file(url), at: destination)
                case .failure: desk.note = "Couldn’t open this file."
                }
            }
        }
        .onChange(of: desk.attachmentDestination) { _, _ in
            destination = nil
            pickingPhoto = false
            pickingFile = false
            if desk.attachmentDestination == nil { desk.preparation.cancel() }
        }
        .task(id: desk.preparation.pending?.id) { [job = desk.preparation.pending] in
            guard let job else { return }
            // The view can be rebuilt while locked. Its replacement can resume
            // this selection, unless the desk or the person cancelled it.
            defer {
                if !Task.isCancelled { desk.preparation.finish(job) }
            }
            do {
                let command: DeskCommand
                switch job.source {
                case .file(let url):
                    let data = try await Task.detached(priority: .userInitiated) {
                        try Self.readDocument(url)
                    }.value
                    try Task.checkCancellation()
                    guard desk.preparation.accepts(job, current: desk.current) else { return }
                    guard let data else {
                        desk.note = "Choose a file up to 4 MB."
                        return
                    }
                    command = .init(action: .file, thread: job.thread, data: data, name: url.lastPathComponent)
                case .photo(let item):
                    guard let data = try await item.loadTransferable(type: Data.self) else {
                        throw CocoaError(.fileReadCorruptFile)
                    }
                    try Task.checkCancellation()
                    let photo = try await Task.detached(priority: .userInitiated) {
                        try Self.jpeg(data)
                    }.value
                    command = .init(action: .photo, thread: job.thread, data: photo)
                }
                try Task.checkCancellation()
                guard desk.preparation.accepts(job, current: desk.current) else { return }
                if !desk.press(command) { desk.note = "Couldn’t attach this item. Try again." }
            } catch {
                if !Task.isCancelled, desk.preparation.accepts(job, current: desk.current) {
                    desk.note = "Couldn’t read this item."
                }
            }
        }
    }

    // A provider can return short chunks or change its reported size while downloading.
    // Read at most one byte over the bridge limit, with access only for this selection.
    nonisolated private static func readDocument(_ url: URL) throws -> String? {
        guard url.startAccessingSecurityScopedResource() else { throw CocoaError(.fileReadNoPermission) }
        defer { url.stopAccessingSecurityScopedResource() }
        let values = try url.resourceValues(forKeys: [.isRegularFileKey, .isSymbolicLinkKey, .fileSizeKey])
        guard values.isRegularFile == true, values.isSymbolicLink != true else {
            throw CocoaError(.fileReadUnsupportedScheme)
        }
        let limit = 4 << 20
        if let size = values.fileSize, size > limit { return nil }
        let file = try FileHandle(forReadingFrom: url)
        defer { try? file.close() }
        var bytes = Data()
        while bytes.count <= limit {
            guard let part = try file.read(upToCount: min(64 << 10, limit + 1 - bytes.count)),
                  !part.isEmpty else { return bytes.base64EncodedString() }
            bytes.append(part)
        }
        return nil
    }

    // Bake in orientation and create a fresh JPEG without the original location or EXIF.
    nonisolated private static func jpeg(_ data: Data) throws -> String {
        guard let source = CGImageSourceCreateWithData(data as CFData, nil) else {
            throw CocoaError(.fileReadCorruptFile)
        }
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: 2048
        ]
        guard let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary) else {
            throw CocoaError(.fileReadCorruptFile)
        }
        let bytes = NSMutableData()
        guard let output = CGImageDestinationCreateWithData(bytes, UTType.jpeg.identifier as CFString, 1, nil)
        else { throw CocoaError(.fileWriteUnknown) }
        CGImageDestinationAddImage(output, image, [kCGImageDestinationLossyCompressionQuality: 0.8] as CFDictionary)
        guard CGImageDestinationFinalize(output) else { throw CocoaError(.fileWriteUnknown) }
        return (bytes as Data).base64EncodedString()
    }
}

struct ArtifactPreview: View {
    let row: TalkRow
    let item: TalkArtifact
    let desk: PhoneDesk
    @Namespace private var transition
    @State private var preview: UIImage?
    @State private var original: UIImage?
    @State private var showing = false
    @State private var thumbnailRequest: UInt32?
    @State private var fullRequest: UInt32?

    var body: some View {
        if item.kind == "Picture", let file = item.file {
            Button { showing = true } label: {
                if let preview {
                    Image(uiImage: preview).resizable().scaledToFit()
                        .frame(maxHeight: 240).clipShape(.rect(cornerRadius: 14))
                } else {
                    Label(item.name, systemImage: "photo").frame(minHeight: 44)
                }
            }
            .accessibilityLabel("Open picture, " + item.name)
            .matchedTransitionSource(id: file, in: transition)
            .onAppear {
                if preview == nil {
                    thumbnailRequest = desk.pictures.request(row: row.id, file: file, desk: desk) { reply in
                        preview = decode(reply)
                    }
                }
            }
            .onDisappear {
                if let thumbnailRequest { desk.pictures.cancel(thumbnailRequest) }
            }
            .sheet(isPresented: $showing, onDismiss: {
                if let fullRequest { desk.pictures.cancel(fullRequest) }
                original = nil
            }) {
                NavigationStack {
                    Group {
                        if let image = original ?? preview {
                            ZoomPicture(image: image).accessibilityLabel(item.name)
                        } else { ProgressView("Opening picture") }
                    }
                    .navigationTitle(item.name)
                    .navigationBarTitleDisplayMode(.inline)
                    .toolbar {
                        Button("Done", systemImage: "xmark") { showing = false }
                    }
                }
                .navigationTransition(.zoom(sourceID: file, in: transition))
                .onAppear {
                    fullRequest = desk.pictures.request(row: row.id, file: file, desk: desk, full: true) { reply in
                        original = decode(reply)
                        if original == nil {
                            showing = false
                            desk.note = reply?.says ?? "Can’t open this picture."
                        }
                    }
                    if fullRequest == nil { showing = false }
                }
            }
        } else {
            Label(item.name, systemImage: "doc").font(.subheadline)
        }
    }

    private func decode(_ reply: PictureReply?) -> UIImage? {
        guard let value = reply?.picture, let data = Data(base64Encoded: value) else { return nil }
        return UIImage(data: data)
    }
}

private struct ZoomPicture: UIViewRepresentable {
    let image: UIImage

    @MainActor final class Coordinator: NSObject, UIScrollViewDelegate {
        let picture = UIImageView()
        func viewForZooming(in scrollView: UIScrollView) -> UIView? { picture }
    }

    func makeCoordinator() -> Coordinator { Coordinator() }
    func makeUIView(context: Context) -> UIScrollView {
        let scroll = UIScrollView()
        scroll.maximumZoomScale = 6
        scroll.delegate = context.coordinator
        let picture = context.coordinator.picture
        picture.contentMode = .scaleAspectFit
        picture.frame = scroll.bounds
        picture.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        scroll.addSubview(picture)
        return scroll
    }
    func updateUIView(_ scroll: UIScrollView, context: Context) {
        context.coordinator.picture.image = image
    }
}
