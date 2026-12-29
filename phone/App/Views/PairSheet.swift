import AVFoundation
#if DEBUG && targetEnvironment(simulator)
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

struct PairSheet: View {
    #if DEBUG && targetEnvironment(simulator)
    @Environment(\.fixtureCamera) private var fixtureCamera
    @Environment(\.scenePhase) private var phase
    #endif
    @State private var mode: PairMode
    @State private var enteredLink = ""
    @FocusState private var typingLink: Bool
    let initial: URL?
    @Environment(\.dismiss) private var dismiss
    @State private var invitation: Invitation?
    @State private var digits = ""
    @State private var scanning = false
    @State private var problem: String?
    @FocusState private var enteringCode: Bool
    let submit: (String, String) -> Void

    init(initial: URL?, mode: PairMode, submit: @escaping (String, String) -> Void) {
        self.initial = initial
        _mode = State(initialValue: initial == nil ? mode : .manual)
        let invitation = initial.flatMap { Invitation($0.absoluteString) }
        _invitation = State(initialValue: invitation)
        if initial != nil && invitation == nil {
            _problem = State(initialValue: "That pairing link is incomplete.")
        }
        self.submit = submit
    }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 20) {
                    if let invitation {
                        Text("Enter the six digits shown on your computer.")
                        SecureField("Six digits", text: $digits)
                            .keyboardType(.numberPad)
                            .textContentType(.oneTimeCode)
                            .font(.title.monospacedDigit())
                            .focused($enteringCode)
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
                    } else {
                        if mode == .scan { camera } else { manual }
                    }
                    if let problem { Text(problem).foregroundStyle(Ink.stopped) }
                }
                .padding(24)
            }
            .navigationTitle("Pair a computer")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
            }
        }
        .preferredColorScheme(.dark)
        .tint(Ink.words)
        .task(id: mode) {
            if mode == .scan && invitation == nil { await scan() }
        }
        .onChange(of: initial) { _, url in
            if let url { receive(url.absoluteString) }
        }
    }

    @ViewBuilder
    private var camera: some View {
        Text("Choose Add a device in Nova on your computer. Point the camera at the code.")
        if scanning {
            CodeScanner(found: receive, failed: unavailable)
                .frame(height: 260)
                .clipShape(.rect(cornerRadius: 20))
                .accessibilityLabel("Point the camera at the code")
        } else {
            ProgressView("Opening camera")
        }
        Button("Paste a link") {
            scanning = false
            problem = nil
            mode = .manual
        }
        .frame(minHeight: 44)
    }

    @ViewBuilder
    private var manual: some View {
        Text("Choose Add a device on your computer. Paste the pairing link first, then enter the six digits.")
        SecureField("Pairing link", text: $enteredLink, prompt: Text("Pairing link").foregroundColor(Ink.quiet))
            .keyboardType(.URL)
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
            .textFieldStyle(.roundedBorder)
            .focused($typingLink)
            .accessibilityIdentifier("pair.link")
            .submitLabel(.next)
            .onSubmit { receive(enteredLink) }
        HStack {
            PasteButton(payloadType: String.self) { values in
                if let link = values.first { receive(link) }
            }
            .tint(Color(white: 0.30))
            .accessibilityLabel("Paste pairing link")
            Spacer()
            Button("Next") { receive(enteredLink) }
                .disabled(enteredLink.isEmpty)
        }
        .controlSize(.large)
        if DataScannerViewController.isSupported {
            Button("Scan code", systemImage: "qrcode.viewfinder") {
                typingLink = false
                problem = nil
                mode = .scan
            }
            .frame(minHeight: 44)
        }
    }

    private func scan() async {
        #if DEBUG && targetEnvironment(simulator)
        if let fixtureCamera {
            do {
                Startup.mark("FixtureRequested")
                let scan = try await FixtureScanner.scan(fixtureCamera)
                guard !Task.isCancelled, mode == .scan, invitation == nil else { return }
                guard phase != .background else { return }
                Startup.mark("FixtureQRRead")
                receive(scan.link)
                if let invitation, Invitation.accepts(scan.digits) {
                    submit(invitation.link, scan.digits)
                    dismiss()
                }
            } catch {
                guard !Task.isCancelled, mode == .scan, invitation == nil else { return }
                unavailable()
                problem = "Couldn’t scan the pairing code."
            }
            return
        }
        #endif
        guard DataScannerViewController.isSupported else {
            unavailable()
            return
        }
        let access = await AVCaptureDevice.requestAccess(for: .video)
        guard !Task.isCancelled, mode == .scan, invitation == nil else { return }
        guard access && DataScannerViewController.isAvailable else {
            unavailable()
            return
        }
        problem = nil
        scanning = true
    }

    private func receive(_ link: String) {
        guard invitation == nil else { return }
        guard let value = Invitation(link) else {
            problem = "Use the pairing link from Nova."
            return
        }
        problem = nil
        scanning = false
        enteredLink = ""
        typingLink = false
        invitation = value
    }

    private func unavailable() {
        scanning = false
        mode = .manual
        problem = nil
    }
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
                if let link = code.payloadStringValue { owner.found(link) }
            }
        }

        func dataScanner(_ scanner: DataScannerViewController,
                         becameUnavailableWithError error: DataScannerViewController.ScanningUnavailable) {
            owner.failed()
        }
    }
}

#if DEBUG && targetEnvironment(simulator)
extension EnvironmentValues {
    @Entry var fixtureCamera: URL? = nil
}

/// Supply an image to Vision in place of a live camera frame. Keep the image
/// off screen and the six digits outside the QR, just as on the desktop.
enum FixtureScanner {
    private struct Join: Decodable {
        let link, digits: String
    }

    static func scan(_ base: URL) async throws -> (link: String, digits: String) {
        let session = URLSession(configuration: .ephemeral)
        defer { session.invalidateAndCancel() }
        let (data, _) = try await session.data(from: base.appending(path: "invite"))
        let join = try JSONDecoder().decode(Join.self, from: data)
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
