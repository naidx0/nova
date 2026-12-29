import SwiftUI

enum Ink {
    static let night = Color(white: 26 / 255)
    static let ultra = Color(white: 7 / 255)
    static let page = Color(white: 17 / 255)
    static let raised = Color(white: 36 / 255)
    static let words = Color(white: 245 / 255)
    static let quiet = Color(white: 180 / 255)
    static let answer = Color(white: 237 / 255)
    static let ask = Color(red: 110 / 255, green: 164 / 255, blue: 1)
    static let working = Color(red: 31 / 255, green: 184 / 255, blue: 92 / 255)
    static let stopped = Color(red: 1, green: 107 / 255, blue: 87 / 255)
}

struct NovaView: View {
    @Bindable var desk: PhoneDesk
    let pair: () -> Void
    @AppStorage("ultraDark") private var ultra = false

    var body: some View {
        NavigationStack(path: $desk.path) {
            Group {
                if desk.paired {
                    sessions
                } else {
                    welcome
                }
            }
            .background((ultra ? Ink.ultra : Ink.night).ignoresSafeArea())
            .navigationDestination(for: PhoneDesk.Page.self) { page in
                switch page {
                case .talk: Talk(desk: desk).id(desk.current)
                case .computers: computers
                case .inbox: sessions
                }
            }
        }
        .tint(Ink.words)
        .preferredColorScheme(.dark)
        .sensoryFeedback(.success, trigger: desk.paired) { !$0 && $1 }
        .alert("Nova", isPresented: Binding(get: { desk.note != nil }, set: { if !$0 { desk.note = nil } })) {
            Button("OK") { desk.note = nil }
        } message: {
            Text(desk.note ?? "")
        }
        .alert("Unsent message", isPresented: Binding(get: { desk.unsaved != nil }, set: { if !$0 { desk.unsaved = nil } })) {
            Button("Copy") { UIPasteboard.general.string = desk.unsaved }
            Button("Dismiss", role: .cancel) {}
        } message: {
            Text(desk.unsaved ?? "")
        }
    }

    private var welcome: some View {
        ScrollView {
            VStack(spacing: 16) {
                NovaFace(lookingUp: desk.pairing).frame(width: 100, height: 100)
                Text("Nova").font(.largeTitle.bold()).accessibilityAddTraits(.isHeader)
                Text("Your agents, in your hand").font(.title3).foregroundStyle(Ink.quiet)
            }
            .multilineTextAlignment(.center)
            .frame(maxWidth: .infinity)
            .padding(24)
        }
        .defaultScrollAnchor(.center, for: .alignment)
        .safeAreaInset(edge: .bottom) {
            Button(action: pair) {
                Label(desk.pairing ? "Pairing…" : "Scan the code", systemImage: "qrcode.viewfinder")
                    .font(.headline).foregroundStyle(.black)
                    .frame(maxWidth: .infinity, minHeight: 44)
            }
            .buttonStyle(.glassProminent)
            .tint(.white)
            .disabled(desk.pairing)
            .accessibilityIdentifier("pair")
            .padding(20)
        }
    }

    private var sessions: some View {
        List {
            if desk.waitingCount > 0 {
                Section("Needs you") { rows(desk.threads.filter { $0.state == "asks" }) }
            }
            rows(desk.threads.filter { $0.state != "asks" })
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .overlay {
            if desk.threads.isEmpty {
                ContentUnavailableView(desk.reach, systemImage: "desktopcomputer")
            }
        }
        .navigationTitle("Sessions")
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                NavigationLink(value: PhoneDesk.Page.computers) {
                    Label("Computers", systemImage: "desktopcomputer")
                }
            }
            ToolbarItemGroup(placement: .bottomBar) {
                if let nova = desk.nova {
                    Button("Nova", systemImage: "waveform") { desk.open(nova) }
                        .disabled(desk.locked)
                }
                Spacer()
                Button("New session", systemImage: "square.and.pencil") {
                    desk.press(.init(action: .new))
                }
                .disabled(desk.locked)
            }
        }
    }

    private func rows(_ items: [Session]) -> some View {
        ForEach(items) { session in
            Button { desk.open(session.id) } label: {
                SessionLabel(session: session)
            }
            .disabled(desk.locked)
            .listRowBackground(Color.clear)
        }
    }

    private var computers: some View {
        List {
            ForEach(desk.computers) { computer in
                VStack(alignment: .leading) {
                    Text(computer.name).font(.headline)
                    Text(computer.words).foregroundStyle(Ink.quiet)
                    Text(computer.reach).font(.caption)
                }
            }
            Button("Pair a computer", action: pair).disabled(desk.pairing)
            Section("Appearance") {
                Toggle("Ultra dark", isOn: $ultra)
            }
        }
        .navigationTitle("Computers")
    }
}

private struct SessionLabel: View {
    let session: Session

    private var state: (String, Color, String) {
        switch session.state {
        case "asks": ("questionmark.circle.fill", Ink.ask, "Needs you")
        case "working": ("waveform", Ink.words, "Working")
        case "stopped": ("stop.circle", Ink.stopped, "Stopped")
        case "fresh": ("checkmark.circle.fill", Ink.working, "New reply")
        default: ("circle", Ink.quiet, session.state)
        }
    }

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 12) {
            if session.state != "idle" {
                Image(systemName: state.0).foregroundStyle(state.1).accessibilityHidden(true)
            }
            VStack(alignment: .leading, spacing: 4) {
                Text(session.name).font(.headline).foregroundStyle(Ink.words)
                if let line = session.line, !line.isEmpty {
                    Text(line).lineLimit(2).font(.subheadline).foregroundStyle(Ink.quiet)
                }
                Text([session.computer, session.project == session.line ? nil : session.project, session.reach == "Here" ? nil : session.reach].compactMap { $0 }.joined(separator: ", "))
                    .font(.footnote).foregroundStyle(Ink.quiet)
            }
            Spacer(minLength: 0)
        }
        .padding(.vertical, 6)
        .contentShape(Rectangle())
        .accessibilityElement(children: .ignore)
        .accessibilityLabel([session.name, session.computer, session.project, state.2, session.reach, session.line]
            .compactMap { $0 }.joined(separator: ", "))
    }
}
