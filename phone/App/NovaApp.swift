import SwiftUI
import LocalAuthentication
import os

@MainActor
enum Startup {
    private static let log = OSSignposter(subsystem: "app.nova.phone", category: "Startup")

    static func mark(_ name: StaticString) {
        log.emitEvent(name)
        #if DEBUG && targetEnvironment(simulator)
        FrameProbe.stage(name)
        #endif
    }
}

@main
struct NovaApp: App {
    init() {
        #if DEBUG && targetEnvironment(simulator)
        FrameProbe.start()
        #endif
        Startup.mark("AppInit")
    }

    var body: some Scene {
        WindowGroup {
            #if DEBUG && targetEnvironment(simulator)
            if FrameProbe.measuringEmpty {
                EmptyLaunch()
            } else {
                Gate().preferredColorScheme(.dark)
            }
            #else
            Gate().preferredColorScheme(.dark)
            #endif
        }
    }
}

#if DEBUG && targetEnvironment(simulator)
/// Same binary and instrumentation, no desk, no invitation, no authentication.
/// Publish the number to XCTest only after measuring the plain SwiftUI surface.
private struct EmptyLaunch: View {
    @State private var measured: Double?

    var body: some View {
        Color.black.ignoresSafeArea()
            .onAppear { FrameProbe.visible { measured = $0 } }
            .overlay {
                if let measured {
                    Text(verbatim: String(measured))
                        .accessibilityIdentifier("baseline.frame")
                }
            }
    }
}
#endif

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
    #if DEBUG && targetEnvironment(simulator)
    @State private var fixture: URL?
    @State private var requesting = false
    #endif
    @State private var problem: String?

    var body: some View {
        ZStack {
            Color.black.ignoresSafeArea()
            if opened && core.previewing && !core.desk.paired {
                // Never show or measure an empty pairing screen over a persisted desk.
                ProgressView("Opening Nova")
            } else if opened {
                NovaView(desk: core.desk) { mode in
                    #if DEBUG && targetEnvironment(simulator)
                    if mode == .scan, let fixture {
                        Task { await scanFixture(fixture) }
                        return
                    }
                    #endif
                    pairing = mode
                }
                .disabled(core.previewing)
                .novaGlance(core.desk)
                .onAppear {
                    #if DEBUG && targetEnvironment(simulator)
                    FrameProbe.visible()
                    #else
                    Startup.mark("ContentAppeared")
                    #endif
                }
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
            Startup.mark("GateReady")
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

    #if DEBUG && targetEnvironment(simulator)
    private func scanFixture(_ base: URL) async {
        guard !requesting else { return }
        requesting = true
        defer { requesting = false }
        do {
            Startup.mark("FixtureRequested")
            let (data, _) = try await URLSession.shared.data(from: base.appending(path: "invite"))
            let join = try JSONDecoder().decode(Join.self, from: data)
            Startup.mark("FixtureReceived")
            guard opened, phase != .background else { return }
            submit(join.link, join.digits)
        } catch {
            core.desk.note = "Couldn’t get the pairing code."
        }
    }
    #endif

    private func unlock() async {
        guard !authenticating, !opened else { return }
        authenticating = true
        defer { authenticating = false }
        do {
            var relay: String?
            #if DEBUG && targetEnvironment(simulator)
            let environment = ProcessInfo.processInfo.environment
            if let address = environment["NOVA_FIXTURE"],
               let base = URL(string: address), base.scheme == "http", base.host == "127.0.0.1",
               let route = environment["NOVA_TEST_RELAY"], let endpoint = URL(string: route),
               endpoint.scheme == "http", endpoint.host == "127.0.0.1" {
                fixture = base
                relay = route
            }
            #endif
            if relay == nil {
                Startup.mark("AuthenticationRequested")
                let context = LAContext()
                guard try await context.evaluatePolicy(.deviceOwnerAuthentication,
                                                       localizedReason: "Open your Nova sessions") else { return }
            }
            guard phase != .background else { return }
            Startup.mark("OpeningDesk")
            try core.start(relay: relay)
            Startup.mark("DeskStarted")
            opened = true
            navigate()
            problem = nil
        } catch {
            problem = "Couldn’t open Nova. Try again."
        }
    }
}
