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

/// Keep the title beside the navigation controls. Compare the offset with the
/// current safe area so the search drawer does not set the initial title size.
struct ListTitle: ViewModifier {
    let title: String
    @State private var compact = false
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    func body(content: Content) -> some View {
        content
            .navigationTitle(title)
            .toolbarTitleDisplayMode(compact ? .inline : .inlineLarge)
            .onScrollGeometryChange(for: Int.self) { geometry in
                let distance = geometry.contentOffset.y + geometry.contentInsets.top
                return distance > 40 ? 1 : (distance < 8 ? -1 : 0)
            } action: { _, zone in
                guard zone != 0, compact != (zone > 0) else { return }
                withAnimation(reduceMotion ? nil : .smooth(duration: 0.22)) {
                    compact = zone > 0
                }
            }
    }
}

struct NovaView: View {
    @Bindable var desk: PhoneDesk
    let pair: (PairMode) -> Void
    @State private var search = ""
    @Environment(\.accessibilityReduceTransparency) private var solid
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.dynamicTypeSize) private var size
    @AppStorage("liveDetails") private var liveDetails = false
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
                    Text("Paste a link")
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

    private struct Entry: Identifiable {
        enum ID: Hashable {
            case session(String)
            case additionalQuestion(String)
        }
        let id: ID
        let session: Session
        let question: HomeQuestion?
    }

    // A session keeps its row identity when its question closes. Additional open
    // questions on the same session still get distinct cards.
    private var entries: [Entry] {
        if !search.isEmpty {
            return desk.threads.compactMap { session in
                let terms = [session.name, session.computer, session.project, session.line]
                guard terms.compactMap({ $0 }).contains(where: { $0.localizedStandardContains(search) }) else {
                    return nil
                }
                return Entry(id: .session(session.id), session: session, question: nil)
            }
        }
        var shown = Set<String>()
        let cards: [Entry] = desk.needs.compactMap { question in
            guard let session = desk.threads.first(where: { $0.id == question.thread }),
                  question.row.ask != nil else { return nil }
            let first = shown.insert(session.id).inserted
            return Entry(id: first ? .session(session.id) : .additionalQuestion(question.id),
                         session: session, question: question)
        }
        let others = desk.threads.filter { !shown.contains($0.id) }
        let priority = ["asks", "working", "fresh"]
        let ordered = priority.flatMap { state in others.filter { $0.state == state } }
            + others.filter { !priority.contains($0.state) }
        return cards + ordered.map { Entry(id: .session($0.id), session: $0, question: nil) }
    }

    private var movement: Animation {
        reduceMotion ? .easeOut(duration: 0.15) : .smooth(duration: 0.23)
    }

    private var sessions: some View {
        Group {
            if size.isAccessibilitySize || solid {
                // Keep even partially scrolled controls out of reach of the bar.
                VStack(spacing: 0) {
                    sessionList.clipped()
                    bottomBar
                }
            } else {
                // The scroll view reserves the bar's measured height at its end.
                // While scrolling, content remains visible through native glass.
                sessionList.safeAreaInset(edge: .bottom, spacing: 0) { bottomBar }
            }
        }
        .modifier(ListTitle(title: "Sessions"))
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                NavigationLink(value: PhoneDesk.Page.computers) {
                    Label("Computers", systemImage: "desktopcomputer")
                }
            }
        }
    }

    private var bottomBar: some View {
        Group {
            if solid {
                HStack(spacing: 10) { actions }
                    .buttonStyle(.borderedProminent)
                    .tint(Ink.raised)
                    .foregroundStyle(Ink.words)
                    .background((ultra ? Ink.ultra : Ink.night).ignoresSafeArea(edges: .bottom))
            } else {
                GlassEffectContainer(spacing: 12) {
                    HStack(spacing: 10) { actions }
                        .buttonStyle(.glass)
                }
            }
        }
        .buttonBorderShape(.circle)
        .labelStyle(.iconOnly)
        .controlSize(.large)
        .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
        .accessibilityShowsLargeContentViewer()
        .padding(.horizontal, 16)
        .padding(.vertical, 8)
    }

    @ViewBuilder private var actions: some View {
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

    private var sessionList: some View {
        let shown = entries
        return List {
            Section {
                if search.isEmpty && (!desk.needs.isEmpty || desk.waitingCount > 0) {
                    Text("Needs you")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(Ink.quiet)
                        .accessibilityAddTraits(.isHeader)
                        .listRowSeparator(.hidden)
                        .listRowBackground(Color.clear)
                }
                ForEach(shown) { entry in
                    VStack(alignment: .leading, spacing: 0) {
                        if let question = entry.question, let ask = question.row.ask {
                            card(question, session: entry.session, ask: ask)
                                .transition(reduceMotion ? AnyTransition.opacity : .scale(scale: 0.9, anchor: .top).combined(with: .opacity))
                        } else {
                            sessionButton(entry.session)
                                .transition(reduceMotion ? AnyTransition.opacity : .move(edge: .bottom).combined(with: .opacity))
                        }
                    }
                    .opacity(entry.session.reach == "Connecting" ? 0.68 : 1)
                    .animation(.easeOut(duration: 0.2), value: entry.session.reach == "Connecting")
                    .listRowInsets(EdgeInsets(top: 0, leading: 20, bottom: 0, trailing: 20))
                    .listRowBackground(Color.clear)
                    .listRowSeparator(.hidden)
                }
            }
            .listSectionSeparator(.hidden)
            if search.isEmpty { StatusRows(desk: desk) }
        }
        .animation(movement, value: desk.needs.map(\.id))
        .animation(movement, value: desk.threads.map(\.id))
        .searchable(text: $search, placement: .navigationBarDrawer(displayMode: .automatic), prompt: "Find a session")
        .refreshable { _ = desk.press(.init(action: .refreshPlans)) }
        .contentMargins(.bottom, 8, for: .scrollContent)
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .overlay {
            if desk.threads.isEmpty && desk.computers.isEmpty {
                ContentUnavailableView(desk.reach, systemImage: "desktopcomputer")
            }
        }
    }

    private func card(_ need: HomeQuestion, session: Session, ask: String) -> some View {
        let header = size.isAccessibilitySize ? AnyLayout(VStackLayout(alignment: .leading)) :
            AnyLayout(HStackLayout(alignment: .firstTextBaseline))
        return VStack(alignment: .leading, spacing: 10) {
            Button { desk.open(need.thread) } label: {
                header {
                    Label(session.name, systemImage: "questionmark.circle.fill")
                        .labelStyle(QuestionName())
                        .font(.headline)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    if let computer = session.computer {
                        Text(computer).font(.footnote).foregroundStyle(Ink.quiet)
                    }
                }
                .frame(minHeight: 44)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel([session.name, session.computer].compactMap { $0 }.joined(separator: ", "))
            .disabled(desk.locked)
            Question(row: need.row, ask: ask, choices: need.row.choices ?? [], desk: desk, homeThread: need.thread)
                .id(ask)
            if need.row.choices?.isEmpty != false {
                Button { desk.open(need.thread) } label: {
                    Text("Write an answer").frame(minHeight: 44)
                }
                .buttonStyle(.plain)
            }
        }
        .padding(.horizontal, 16)
        .padding(.top, 6)
        .padding(.bottom, 16)
        .background(ultra ? Ink.night : Ink.raised, in: .rect(cornerRadius: 20))
        .padding(.vertical, 8)
    }

    private struct QuestionName: LabelStyle {
        func makeBody(configuration: Configuration) -> some View {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                configuration.icon.foregroundStyle(Ink.ask)
                configuration.title.foregroundStyle(Ink.words)
            }
        }
    }

    private func sessionButton(_ session: Session) -> some View {
        Button { desk.open(session.id) } label: {
            SessionLabel(session: session)
        }
        .buttonStyle(.plain)
        .disabled(desk.locked)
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

    private var computers: some View {
        List {
            ForEach(desk.computers) { computer in
                VStack(alignment: .leading) {
                    Text(computer.name).font(.headline)
                    Text(computer.reach == "Here" ? "Connected" : computer.reach)
                        .font(.subheadline).foregroundStyle(Ink.quiet)
                }
            }
            Button("Pair a computer") { pair(.scan) }.disabled(desk.pairing)
            Section {
                Toggle("Session details and approvals", isOn: $liveDetails)
            } header: {
                Text("Live Activity")
            } footer: {
                Text("Shows names, steps and commands on the Lock Screen. Answers require authentication.")
            }
            Section("Appearance") {
                let layout = size.isAccessibilitySize ? AnyLayout(VStackLayout(spacing: 16)) :
                    AnyLayout(HStackLayout(spacing: 12))
                layout {
                    appearance("Night", dark: false)
                    appearance("Ultra dark", dark: true)
                }
                .listRowInsets(EdgeInsets())
                .listRowBackground(Color.clear)
            }
        }
        .scrollContentBackground(.hidden)
        .background((ultra ? Ink.ultra : Ink.night).ignoresSafeArea())
        .navigationTitle("Computers")
        .navigationBarTitleDisplayMode(.large)
    }

    private func appearance(_ name: String, dark: Bool) -> some View {
        let selected = dark == ultra
        return Button {
            withAnimation(movement) { ultra = dark }
        } label: {
            VStack(spacing: 10) {
                VStack(alignment: .leading, spacing: 12) {
                    NovaFace().frame(width: 24, height: 24)
                    HStack {
                        Image(systemName: "waveform")
                        Capsule().frame(height: 6)
                    }
                    HStack {
                        Image(systemName: "moon")
                        Capsule().frame(height: 6).padding(.trailing, 22)
                    }
                    .foregroundStyle(Ink.quiet)
                }
                .font(.caption)
                .padding(18)
                .frame(maxWidth: .infinity)
                .background(dark ? Ink.ultra : Ink.night, in: .rect(cornerRadius: 14))
                .padding(6)
                .background(dark ? Ink.night : Color(white: 0.22), in: .rect(cornerRadius: 20))
                .accessibilityHidden(true)
                Label(name, systemImage: selected ? "checkmark.circle.fill" : "circle")
                    .font(.subheadline)
                    .foregroundStyle(selected ? Ink.words : Ink.quiet)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(name)
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}
