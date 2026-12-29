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
    let pair: (PairMode) -> Void
    @State private var search = ""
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
                case .inbox: InboxView(desk: desk)
                }
            }
        }
        .tint(Ink.words)
        .preferredColorScheme(.dark)
        .sensoryFeedback(.success, trigger: desk.doneFeedback)
        .sensoryFeedback(.warning, trigger: desk.needs.count) { $1 > $0 }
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
        .defaultScrollAnchor(UnitPoint(x: 0.5, y: 0.7), for: .alignment)
        .safeAreaInset(edge: .bottom) {
            VStack(spacing: 8) {
                Button { pair(.scan) } label: {
                    Label(desk.pairing ? "Pairing…" : "Pair a computer", systemImage: "qrcode.viewfinder")
                        .font(.headline).foregroundStyle(.black)
                        .frame(maxWidth: .infinity, minHeight: 44)
                }
                .buttonStyle(.glassProminent)
                .tint(.white)
                .accessibilityIdentifier("pair")
                .accessibilityHint("Opens the camera to scan the code on your computer.")
                Button { pair(.manual) } label: {
                    Text("Type the code")
                        .frame(maxWidth: .infinity, minHeight: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("pair.manual")
                .accessibilityHint("Use a pairing link and six digits without the camera.")
            }
            .disabled(desk.pairing)
            .padding(20)
        }
    }

    private var sessions: some View {
        let visible = Set(desk.needs.map(\.thread))
        let other = desk.threads.filter { session in
            if search.isEmpty { return !visible.contains(session.id) }
            return [session.name, session.computer, session.project, session.line]
                .compactMap { $0 }.contains { $0.localizedStandardContains(search) }
        }
        return List {
            if search.isEmpty && (!desk.needs.isEmpty || desk.waitingCount > 0) {
                Section("Needs you") {
                    ForEach(desk.needs) { need in
                        if let session = desk.threads.first(where: { $0.id == need.thread }),
                           let ask = need.row.ask {
                            VStack(alignment: .leading, spacing: 12) {
                                Button { desk.open(need.thread) } label: {
                                    Text([session.name, session.computer].compactMap { $0 }.joined(separator: ", "))
                                        .foregroundStyle(Ink.quiet)
                                        .frame(minHeight: 44, alignment: .leading)
                                }
                                .buttonStyle(.plain)
                                Question(row: need.row, ask: ask, choices: need.row.choices ?? [],
                                         desk: desk, homeThread: need.thread)
                                if need.row.choices?.isEmpty != false {
                                    Button("Write an answer") { desk.open(need.thread) }.buttonStyle(.plain)
                                }
                            }
                            .padding(.bottom, 12)
                            .listRowBackground(Color.clear)
                        }
                    }
                    rows(other.filter { $0.state == "asks" })
                }
            } else if !search.isEmpty {
                rows(other.filter { $0.state == "asks" })
            }
            rows(other.filter { $0.state == "working" })
            rows(other.filter { $0.state == "fresh" })
            rows(other.filter { !["asks", "working", "fresh"].contains($0.state) })
            if search.isEmpty {
                StatusRows(desk: desk)
            }
        }
        .searchable(text: $search, placement: .navigationBarDrawer(displayMode: .automatic), prompt: "Find a session")
        .refreshable { _ = desk.press(.init(action: .refreshPlans)) }
        .contentMargins(.bottom, 86, for: .scrollContent)
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .overlay {
            if desk.threads.isEmpty && desk.computers.isEmpty {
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
                    Button { desk.open(nova) } label: {
                        NovaFace().frame(width: 30, height: 30)
                    }
                    .accessibilityLabel("Nova")
                        .disabled(desk.locked)
                }
                if desk.inbox != nil {
                    Button("Inbox", systemImage: "tray") { desk.showInbox() }
                        .accessibilityIdentifier("inbox")
                }
                Spacer()
                Button("New session", systemImage: "square.and.pencil") {
                    desk.press(.init(action: .new))
                }
                .accessibilityIdentifier("newSession")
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
            .swipeActions(edge: .leading) {
                if let nova = desk.nova {
                    Button("Nova", systemImage: "waveform") { desk.open(nova) }
                }
            }
            .swipeActions(edge: .trailing, allowsFullSwipe: false) {
                Button("Settle", systemImage: "archivebox") {
                    desk.press(.init(action: .settle, thread: session.id, settled: true))
                }
                if session.state == "working" {
                    Button("Stop", systemImage: "stop.fill", role: .destructive) {
                        desk.press(.init(action: .stopHome, thread: session.id))
                    }
                }
            }
            .contextMenu {
                Button(session.pinned == true ? "Unpin" : "Pin", systemImage: "pin") {
                    desk.press(.init(action: .pin, thread: session.id, pinned: session.pinned != true))
                }
            }
        }
    }

    private var computers: some View {
        List {
            ForEach(desk.computers) { computer in
                VStack(alignment: .leading) {
                    Text(computer.name).font(.headline)
                    Text(computer.words).foregroundStyle(Ink.quiet)
                    Text(computer.reach == "Here" ? "Connected" : computer.reach).font(.caption)
                }
            }
            Button("Pair a computer") { pair(.scan) }.disabled(desk.pairing)
            Section("Appearance") {
                Toggle("Ultra dark", isOn: $ultra)
            }
        }
        .navigationTitle("Computers")
    }
}
