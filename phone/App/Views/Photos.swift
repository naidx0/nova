import SwiftUI
import PhotosUI
import ImageIO
import UniformTypeIdentifiers

struct PhotoButton: View {
    let desk: PhoneDesk
    @State private var selection: PhotosPickerItem?
    @State private var loading = false

    var body: some View {
        PhotosPicker(selection: $selection, matching: .images) {
            Label("Attach photo", systemImage: "photo")
                .frame(minWidth: 44, minHeight: 44)
        }
        .buttonStyle(.glass)
        .buttonBorderShape(.circle)
        .labelStyle(.iconOnly)
        .disabled(desk.locked || loading)
        .task(id: selection) {
            guard let item = selection, let thread = desk.current else { return }
            loading = true
            defer { loading = false; selection = nil }
            do {
                guard let data = try await item.loadTransferable(type: Data.self) else {
                    throw CocoaError(.fileReadCorruptFile)
                }
                let photo = try await Task.detached(priority: .userInitiated) {
                    try Self.jpeg(data)
                }.value
                try Task.checkCancellation()
                guard thread == desk.current else { return }
                if !desk.press(.init(action: .photo, thread: thread, data: photo)) {
                    desk.note = "Couldn’t attach the photo. Try again."
                }
            } catch {
                if !Task.isCancelled { desk.note = "Couldn’t read this photo." }
            }
        }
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
