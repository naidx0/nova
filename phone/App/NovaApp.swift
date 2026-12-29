import SwiftUI
import LocalAuthentication

@main
struct NovaApp: App {
    var body: some Scene {
        WindowGroup { Gate().preferredColorScheme(.dark) }
    }
}

private struct Join: Decodable {
    let link, digits, relay: String
}

private struct Gate: View {
    @Environment(\.scenePhase) private var phase
    @State private var core = Core()
    @State private var opened = false
    @State private var authenticating = false
    @State private var pairing = false
    @State private var incoming: URL?
    @State private var fixture: Join?
    @State private var problem: String?

    var body: some View {
        ZStack {
            Color.black.ignoresSafeArea()
            if opened {
                NovaView(desk: core.desk) {
                    if let fixture { submit(fixture.link, fixture.digits) }
                    else { pairing = true }
                }
                .sheet(isPresented: $pairing, onDismiss: { incoming = nil }) {
                    PairSheet(initial: incoming, submit: submit)
                }
                .onChange(of: core.desk.reading, initial: true) { _, reading in
                    core.desk.press(.init(action: .active, reading: reading))
                }
            } else {
                VStack(spacing: 20) {
                    Text("Nova").font(.largeTitle.bold())
                    if let problem { Text(problem).multilineTextAlignment(.center) }
                    Button("Unlock", systemImage: "faceid") { Task { await unlock() } }
                        .buttonStyle(.glass).disabled(authenticating)
                }.padding()
            }
        }
        .onOpenURL { url in
            incoming = url
            if opened { pairing = true }
        }
        .onChange(of: phase) { _, phase in
            if phase == .background {
                opened = false
                pairing = false
                core.desk.press(.init(action: .active, reading: false))
            }
        }
        .task { await unlock() }
    }

    private func submit(_ link: String, _ digits: String) {
        core.desk.press(.init(action: .pair, link: link, digits: digits))
    }

    private func unlock() async {
        guard !authenticating, !opened else { return }
        authenticating = true
        defer { authenticating = false }
        do {
            #if DEBUG && targetEnvironment(simulator)
            if let address = ProcessInfo.processInfo.environment["NOVA_FIXTURE"],
               let base = URL(string: address), base.scheme == "http", base.host == "127.0.0.1" {
                let (data, _) = try await URLSession.shared.data(from: base.appending(path: "invite"))
                fixture = try JSONDecoder().decode(Join.self, from: data)
            }
            #endif
            if fixture == nil {
                let context = LAContext()
                guard try await context.evaluatePolicy(.deviceOwnerAuthentication,
                                                       localizedReason: "Open your Nova sessions") else { return }
            }
            guard phase != .background else { return }
            try core.start(relay: fixture?.relay)
            opened = true
            pairing = incoming != nil
            problem = nil
        } catch {
            problem = "Couldn’t open Nova. Try again."
        }
    }
}
