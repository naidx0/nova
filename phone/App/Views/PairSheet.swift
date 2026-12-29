import AVFoundation
import SwiftUI
import Vision
import VisionKit

enum PairMode: String, Identifiable {
    case scan, manual
    var id: String { rawValue }
}

struct PairSheet: View {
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
        Button("Type the code") {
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
        problem = "Camera unavailable. Use the pairing link."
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
