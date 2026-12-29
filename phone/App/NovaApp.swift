import SwiftUI
import LocalAuthentication
import os
#if NOVA_WALK && targetEnvironment(simulator)
import QuartzCore
#endif

@MainActor
enum Startup {
    private static let log = OSSignposter(subsystem: "app.nova.phone", category: "Startup")

    static func mark(_ name: StaticString) {
        log.emitEvent(name)
        #if NOVA_WALK && targetEnvironment(simulator)
        FrameProbe.stage(name)
        #endif
    }
}

#if NOVA_WALK && targetEnvironment(simulator)
/// Timestamp entry before SwiftUI creates the app. The original probe still
/// starts in NovaApp.init, for both the empty control and a real desk.
@MainActor
@main
private enum WalkMain {
    private(set) static var entry = 0.0

    static func main() {
        entry = CACurrentMediaTime()
        NovaApp.main()
    }
}
#endif

#if !NOVA_WALK || !targetEnvironment(simulator)
@main
#endif
struct NovaApp: App {
    init() {
        #if NOVA_WALK && targetEnvironment(simulator)
        FrameProbe.start(entry: WalkMain.entry)
        #endif
        Startup.mark("AppInit")
    }

    var body: some Scene {
        WindowGroup {
            #if NOVA_WALK && targetEnvironment(simulator)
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

#if NOVA_WALK && targetEnvironment(simulator)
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

private struct Gate: View {
    @Environment(\.scenePhase) private var phase
    @State private var core = Core()
    @State private var opened = false
    @State private var authenticating = false
    @State private var retry = false
    @State private var pairing: PairMode?
    @State private var resume = false
    @State private var incoming: URL?
    #if NOVA_WALK && targetEnvironment(simulator)
    @State private var fixture: URL?
    #endif
    @State private var problem: String?

    var body: some View {
        ZStack {
            Color.black.ignoresSafeArea()
            if opened && core.previewing {
                if core.desk.threads.isEmpty {
                    ProgressView("Opening Nova")
                } else {
                    SavedChats(rows: core.desk.threads, appeared: core.savedRowAppeared)
                }
            } else if opened {
                NovaView(desk: core.desk) { mode in
                    pairing = mode
                }
                .novaGlance(core.desk, previewing: core.previewing)
                .onAppear {
                    #if NOVA_WALK && targetEnvironment(simulator)
                    FrameProbe.visible()
                    #else
                    Startup.mark("ContentAppeared")
                    #endif
                }
                .sheet(item: $pairing, onDismiss: { incoming = nil }) { mode in
                    #if NOVA_WALK && targetEnvironment(simulator)
                    PairSheet(initial: incoming, mode: mode, submit: submit)
                        .environment(\.fixtureCamera, fixture)
                        .environment(\.fixtureSecondComputer, core.desk.paired)
                    #else
                    PairSheet(initial: incoming, mode: mode, submit: submit)
                    #endif
                }
                .onChange(of: core.desk.reading, initial: true) { _, reading in
                    core.desk.press(.init(action: .active, reading: reading))
                }
            } else if retry {
                VStack(spacing: 20) {
                    Text("Nova").font(.largeTitle.bold())
                    if let problem { Text(problem).multilineTextAlignment(.center) }
                    Button("Unlock", systemImage: "faceid") { Task { await unlock() } }
                        .buttonStyle(.glass).disabled(authenticating)
                }.padding()
            } else {
                NovaFace().frame(width: 72, height: 72)
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel("Opening Nova")
            }
        }
        .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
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
            #if NOVA_WALK && targetEnvironment(simulator)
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
            core.desk.showChats()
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
        defer {
            authenticating = false
            retry = !opened
        }
        do {
            var relay: String?
            #if NOVA_WALK && targetEnvironment(simulator)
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

/// Rust has authorized these rows, but cannot yet accept presses. Lay out
/// just the visible chats before initializing interactive navigation and glass.
private struct SavedChats: View {
    let rows: [Session]
    let appeared: () -> Void
    @AppStorage("ultraDark") private var ultra = true

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
                Text("Chats")
                    .font(.title.bold())
                    .accessibilityAddTraits(.isHeader)
                    .padding(.vertical, 12)
                Text("Connecting")
                    .font(.subheadline)
                    .foregroundStyle(Ink.quiet)
                    .padding(.bottom, 8)
                ForEach(ChatScope.ordered(rows)) { row in
                    SessionLabel(session: row)
                        .onAppear(perform: appeared)
                }
            }
            .padding(.horizontal, 20)
        }
        .background((ultra ? Ink.ultra : Ink.page).ignoresSafeArea())
    }
}
