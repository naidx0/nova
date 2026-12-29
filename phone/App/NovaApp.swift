import SwiftUI
import LocalAuthentication

@main
struct NovaApp: App {
    init() {
        #if DEBUG && targetEnvironment(simulator)
        FrameProbe.start()
        #endif
    }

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
    @State private var pairing: PairMode?
    @State private var resume = false
    @State private var incoming: URL?
    @State private var fixture: Join?
    @State private var problem: String?

    var body: some View {
        ZStack {
            Color.black.ignoresSafeArea()
            if opened {
                NovaView(desk: core.desk) { mode in
                    if mode == .scan, let fixture { submit(fixture.link, fixture.digits) }
                    else { pairing = mode }
                }
                .novaGlance(core.desk)
                #if DEBUG && targetEnvironment(simulator)
                .onAppear { FrameProbe.visible() }
                #endif
                .sheet(item: $pairing, onDismiss: { incoming = nil }) { mode in
                    PairSheet(initial: incoming, mode: mode, submit: submit)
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
            if opened { navigate() }
        }
        .onChange(of: phase) { _, phase in
            if phase == .background {
                resume = opened
                opened = false
                pairing = nil
                core.desk.press(.init(action: .active, reading: false))
            } else if phase == .active && resume {
                resume = false
                Task { await unlock() }
            }
        }
        .task {
            #if DEBUG && targetEnvironment(simulator)
            // The unit-test host has no desk. Only the UI runner launches a paired fixture.
            if ProcessInfo.processInfo.environment["NOVA_WALK_URL"] != nil && ProcessInfo.processInfo.environment["NOVA_FIXTURE"] == nil { return }
            #endif
            await unlock()
        }
    }

    private func navigate() {
        guard let incoming else { return }
        if GlanceDestination.matches(incoming) {
            pairing = nil
            self.incoming = nil
            core.desk.path = []
        } else if pairing == nil {
            pairing = .manual
        }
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
            navigate()
            problem = nil
        } catch {
            problem = "Couldn’t open Nova. Try again."
        }
    }
}
