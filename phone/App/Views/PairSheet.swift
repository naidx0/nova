import AVFoundation
import SwiftUI
import Vision
import VisionKit

struct PairSheet: View {
    @Environment(\.dismiss) private var dismiss
    @State private var invitation: Invitation?
    @State private var digits = ""
    @State private var scanning = false
    @State private var problem: String?
    @FocusState private var enteringCode: Bool
    let submit: (String, String) -> Void

    init(initial: URL?, submit: @escaping (String, String) -> Void) {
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
                        Text("Choose Add a device on your computer. Scan the square code or paste the link.")
                        if scanning {
                            CodeScanner(found: receive, failed: unavailable)
                                .frame(height: 260)
                                .clipShape(.rect(cornerRadius: 20))
                                .accessibilityLabel("Point the camera at the code")
                        } else {
                            Button("Scan code", systemImage: "qrcode.viewfinder") {
                                Task { await scan() }
                            }
                            .buttonStyle(.glass)
                            .controlSize(.large)
                        }
                        PasteButton(payloadType: String.self) { values in
                            if let link = values.first { receive(link) }
                        }
                        .accessibilityLabel("Paste pairing link")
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
        .task { if invitation == nil && problem == nil { await scan() } }
        .sensoryFeedback(.selection, trigger: invitation != nil)
    }

    private func scan() async {
        guard DataScannerViewController.isSupported,
              await AVCaptureDevice.requestAccess(for: .video),
              DataScannerViewController.isAvailable else {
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
        invitation = value
    }

    private func unavailable() {
        scanning = false
        problem = "Camera unavailable. Paste the link instead."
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
