import AVFoundation
#if NOVA_WALK && targetEnvironment(simulator)
import CoreImage
import CoreImage.CIFilterBuiltins
#endif
import SwiftUI
import Vision
import VisionKit

enum PairMode: String, Identifiable {
    case scan, manual
    var id: String { rawValue }
}

struct NovaSheetGlass: ViewModifier {
    @Environment(\.accessibilityReduceTransparency) private var solid

    func body(content: Content) -> some View {
        content.presentationBackground {
            if solid {
                Ink.raised
            } else {
                Color.clear.glassEffect(.regular, in: .rect)
            }
        }
    }
}

struct PairSheet: View {
    #if NOVA_WALK && targetEnvironment(simulator)
    @Environment(\.fixtureSecondComputer) private var fixtureSecondComputer
    @Environment(\.fixtureCamera) private var fixtureCamera
    @Environment(\.scenePhase) private var phase
    @State private var fixtureAction: PairingScreen?
    #endif
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var screen: PairingScreen
    @State private var enteredLink = ""
    @FocusState private var typingLink: Bool
    let initial: URL?
    @Environment(\.dismiss) private var dismiss
    @State private var invitation: Invitation?
    @State private var digits = ""
    @State private var problem: String?
    @FocusState private var enteringCode: Bool
    let submit: (String, String) -> Void

    init(initial: URL?, mode: PairMode, submit: @escaping (String, String) -> Void) {
        self.initial = initial
        _screen = State(initialValue: PairingScreen(scan: mode == .scan, hasLink: initial != nil))
        let invitation = initial.flatMap { Invitation($0.absoluteString) }
        _invitation = State(initialValue: invitation)
        if initial != nil && invitation == nil {
            _problem = State(initialValue: "That pairing link is incomplete.")
        }
        self.submit = submit
    }

    var body: some View {
        NavigationStack {
            Group {
                if let invitation {
                    ScrollView {
                        VStack(alignment: .leading, spacing: 20) {
                            Text("Enter the six digits shown on your computer.")
                            SecureField("Six digits", text: $digits)
                                .keyboardType(.numberPad)
                                .textContentType(.oneTimeCode)
                                .font(.title.monospacedDigit())
                                .focused($enteringCode)
                                .modifier(InputSurface())
                                .onTapGesture { enteringCode = true }
                                .accessibilityIdentifier("digits")
                                .onAppear { enteringCode = true }
                            Button {
                                submit(invitation.link, digits)
                                digits = ""
                                dismiss()
                            } label: {
                                Text("Pair").frame(maxWidth: .infinity, minHeight: 44)
                            }
                            .buttonStyle(.glassProminent)
                            .disabled(!Invitation.accepts(digits))
                        }
                        .padding(24)
                    }
                } else if screen == .manual {
                    ScrollView { manual.padding(24) }
                } else {
                    camera
                }
            }
            .navigationTitle("Pair a computer")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                if typeSize <= .xLarge {
                    ToolbarItem(placement: .principal) {
                        Label { Text("Pair a computer").font(.headline) } icon: {
                            DeviceSign(name: "phone")
                        }
                        .labelStyle(.titleAndIcon)
                        .accessibilityAddTraits(.isHeader)
                    }
                }
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
            }
        }
        .modifier(NovaSheetGlass())
        .preferredColorScheme(.dark)
        .tint(Ink.words)
        .task(id: screen) {
            if screen == .opening && invitation == nil { await openCamera() }
        }
        #if NOVA_WALK && targetEnvironment(simulator)
        .task(id: fixtureAction) {
            if let fixtureAction, let fixtureCamera {
                await useFixture(fixtureCamera, for: fixtureAction)
            }
        }
        #endif
        .onChange(of: initial) { _, url in
            if let url, invitation == nil {
                screen = .manual
                receive(url.absoluteString)
            }
        }
    }

    private var camera: some View {
        VStack(spacing: 12) {
            switch screen {
            case .opening:
                ProgressView("Opening camera")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            case .scanning:
                preview
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .clipShape(.rect(cornerRadius: 24))
                Text("Scan the code in Nova on your computer")
                    .font(.subheadline)
                    .multilineTextAlignment(.center)
            case .failed:
                ScrollView {
                    VStack(spacing: 20) {
                        Text("Couldn't read the code").font(.headline)
                        Button("Try again") { screen.retry() }
                            .buttonStyle(.glass)
                            .controlSize(.large)
                            .accessibilityIdentifier("camera.retry")
                    }
                    .multilineTextAlignment(.center)
                    .padding()
                    .frame(maxWidth: .infinity)
                }
                .defaultScrollAnchor(.center, for: .alignment)
            case .manual:
                EmptyView()
            }
            // Reserve a separate row inside the sheet. The preview and
            // the sheet's bottom gesture area must not own this tap.
            Button {
                screen = .manual
                #if NOVA_WALK && targetEnvironment(simulator)
                fixtureAction = nil
                #endif
            } label: {
                Text("Paste a link")
                    .frame(maxWidth: .infinity, minHeight: 48)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .foregroundStyle(Ink.words)
            .accessibilityIdentifier("pair.camera.manual")
            .layoutPriority(1)
        }
        .padding(.horizontal, 16)
    }

    @ViewBuilder
    private var preview: some View {
        #if NOVA_WALK && targetEnvironment(simulator)
        if fixtureCamera != nil {
            ZStack {
                Ink.raised
                    .accessibilityElement()
                    .accessibilityLabel("Simulator camera")
                    .accessibilityIdentifier("camera.preview")
                Button("Scan", systemImage: "qrcode.viewfinder") { fixtureAction = .scanning }
                    .font(.largeTitle)
                    .labelStyle(.iconOnly)
                    .frame(minWidth: 52, minHeight: 52)
                    .buttonStyle(.glass)
                    .buttonBorderShape(.circle)
                    .disabled(fixtureAction != nil)
                    .accessibilityIdentifier("fixture.scan")
            }
        } else {
            liveCamera
        }
        #else
        liveCamera
        #endif
    }

    private var liveCamera: some View {
        CodeScanner(found: { link in
            guard screen == .scanning else { return }
            receive(link)
        }, failed: {
            if screen == .scanning && invitation == nil { screen = .failed }
        })
        .accessibilityLabel("Camera")
        .accessibilityIdentifier("camera.preview")
    }

    private var manual: some View {
        VStack(alignment: .leading, spacing: 16) {
            SecureField("Pairing link", text: $enteredLink, prompt: Text("Pairing link").foregroundColor(Ink.quiet))
                .keyboardType(.URL)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .focused($typingLink)
                .modifier(InputSurface())
                .onTapGesture { typingLink = true }
                .accessibilityIdentifier("pair.link")
                .submitLabel(.next)
                .onSubmit { receive(enteredLink) }
            ViewThatFits(in: .horizontal) {
                HStack {
                    paste
                    Spacer()
                    next
                }
                VStack(alignment: .leading, spacing: 12) {
                    paste
                    next
                }
            }
            .controlSize(.large)
            if let problem { Text(problem).foregroundStyle(Ink.stopped) }
        }
    }

    private var next: some View {
        Button { receive(enteredLink) } label: {
            Text("Next").frame(minWidth: 48, minHeight: 44).contentShape(Rectangle())
        }
        .buttonStyle(.glass)
        .buttonBorderShape(.capsule)
        .controlSize(.large)
        .accessibilityIdentifier("pair.next")
        .disabled(enteredLink.isEmpty)
    }

    @ViewBuilder
    private var paste: some View {
        #if NOVA_WALK && targetEnvironment(simulator)
        if fixtureCamera != nil {
            Button("Paste", systemImage: "doc.on.clipboard") { fixtureAction = .manual }
                .buttonStyle(.glass)
                .disabled(fixtureAction != nil)
                .accessibilityIdentifier("fixture.paste")
        } else {
            systemPaste
        }
        #else
        systemPaste
        #endif
    }

    private var systemPaste: some View {
        PasteButton(payloadType: String.self) { values in
            if let link = values.first { receive(link) }
        }
        .tint(Color(white: 0.30))
        .accessibilityLabel("Paste pairing link")
    }

    private func openCamera() async {
        #if NOVA_WALK && targetEnvironment(simulator)
        if fixtureCamera != nil {
            screen = .scanning
            return
        }
        #endif
        guard DataScannerViewController.isSupported else {
            screen = .manual
            return
        }
        let granted = await AVCaptureDevice.requestAccess(for: .video)
        guard !Task.isCancelled, screen == .opening, invitation == nil else { return }
        screen = .camera(granted: granted, available: DataScannerViewController.isAvailable)
    }

    private func receive(_ link: String) {
        guard invitation == nil else { return }
        guard let value = screen.receive(link) else {
            if screen == .manual { problem = "Use the pairing link from Nova." }
            return
        }
        problem = nil
        enteredLink = ""
        typingLink = false
        invitation = value
    }

    #if NOVA_WALK && targetEnvironment(simulator)
    private func useFixture(_ url: URL, for source: PairingScreen) async {
        defer { if fixtureAction == source { fixtureAction = nil } }
        do {
            let result = try await FixtureScanner.read(url, scan: source == .scanning, second: fixtureSecondComputer)
            guard !Task.isCancelled, screen == source, invitation == nil, phase != .background else { return }
            if source == .scanning { Startup.mark("FixtureQRRead") }
            receive(result.link)
            if let invitation, Invitation.accepts(result.digits) {
                submit(invitation.link, result.digits)
                dismiss()
            }
        } catch {
            guard !Task.isCancelled, screen == source, invitation == nil else { return }
            if source == .scanning { screen = .failed }
            else { problem = "Couldn’t read the link." }
        }
    }
    #endif
}

private struct CodeScanner: UIViewControllerRepresentable {
    let found: (String) -> Void
    let failed: () -> Void

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeUIViewController(context: Context) -> DataScannerViewController {
        let scanner = DataScannerViewController(
            recognizedDataTypes: [.barcode(symbologies: [.qr])],
            recognizesMultipleItems: false, isHighlightingEnabled: true
        )
        scanner.delegate = context.coordinator
        Task { @MainActor [weak scanner] in
            guard let scanner, scanner.delegate != nil else { return }
            do { try scanner.startScanning() }
            catch { failed() }
        }
        return scanner
    }

    func updateUIViewController(_ scanner: DataScannerViewController, context: Context) {}

    static func dismantleUIViewController(_ scanner: DataScannerViewController, coordinator: Coordinator) {
        scanner.delegate = nil
        scanner.stopScanning()
    }

    @MainActor
    final class Coordinator: NSObject, DataScannerViewControllerDelegate {
        let owner: CodeScanner
        init(_ owner: CodeScanner) { self.owner = owner }

        func dataScanner(_ scanner: DataScannerViewController, didAdd addedItems: [RecognizedItem],
                         allItems: [RecognizedItem]) {
            for case .barcode(let code) in addedItems {
                owner.found(code.payloadStringValue ?? "")
            }
        }

        func dataScanner(_ scanner: DataScannerViewController,
                         becameUnavailableWithError error: DataScannerViewController.ScanningUnavailable) {
            owner.failed()
        }
    }
}

#if NOVA_WALK && targetEnvironment(simulator)
extension EnvironmentValues {
    @Entry var fixtureSecondComputer: Bool = false
    @Entry var fixtureCamera: URL? = nil
}

/// Supply an image to Vision in place of a live camera frame. Keep the image
/// off screen and the six digits outside the QR, just as on the desktop.
enum FixtureScanner {
    private struct Join: Decodable {
        let link, digits: String
    }

    static func read(_ base: URL, scan: Bool, second: Bool) async throws -> (link: String, digits: String) {
        let session = URLSession(configuration: .ephemeral)
        defer { session.invalidateAndCancel() }
        let (data, _) = try await session.data(from: base.appending(path: second ? "invite2" : "invite"))
        let join = try JSONDecoder().decode(Join.self, from: data)
        guard scan else { return (join.link, join.digits) }
        guard let invitation = Invitation(join.link) else { throw URLError(.badServerResponse) }
        return (try readPicture(invitation.fixtureQR), join.digits)
    }

    static func readPicture(_ payload: String) throws -> String {
        let generator = CIFilter.qrCodeGenerator()
        generator.message = Data(payload.utf8)
        generator.correctionLevel = "M"
        guard let code = generator.outputImage else { throw URLError(.cannotDecodeContentData) }
        let paper = CIImage(color: CIColor.white).cropped(to: code.extent.insetBy(dx: -4, dy: -4))
        let picture = code.composited(over: paper).transformed(by: CGAffineTransform(scaleX: 10, y: 10))
        // The simulator VM has no neural accelerator. Render a crisp QR on
        // the CPU and use the original Vision barcode detector revision.
        let context = CIContext(options: [.useSoftwareRenderer: true])
        guard let image = context.createCGImage(picture, from: picture.extent) else {
            throw URLError(.cannotDecodeContentData)
        }
        let request = VNDetectBarcodesRequest()
        request.revision = VNDetectBarcodesRequestRevision1
        request.usesCPUOnly = true
        request.symbologies = [.qr]
        let reader = VNImageRequestHandler(cgImage: image, options: [:])
        if (try? reader.perform([request])) != nil,
           let decoded = request.results?.first?.payloadStringValue {
            return decoded
        }
        // Both readers must recover the text from pixels. Never substitute
        // the generated payload when this host cannot run Vision.
        let detector = CIDetector(ofType: CIDetectorTypeQRCode, context: context,
                                  options: [CIDetectorAccuracy: CIDetectorAccuracyHigh])
        let feature = detector?.features(in: CIImage(cgImage: image)).first as? CIQRCodeFeature
        guard let decoded = feature?.messageString else {
            throw URLError(.cannotDecodeContentData)
        }
        return decoded
    }
}
#endif
