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

struct InputSurface: ViewModifier {
    @Environment(\.accessibilityReduceTransparency) private var solid

    func body(content: Content) -> some View {
        content
            .textFieldStyle(.plain)
            .padding(.horizontal, 16)
            .padding(.vertical, 2)
            .frame(maxWidth: .infinity, minHeight: 48, alignment: .leading)
            .contentShape(.capsule)
            .background(solid ? Ink.raised : .clear, in: .capsule)
            .glassEffect(solid ? .identity : .regular, in: .capsule)
    }
}

/// Keep the title beside the navigation controls. Compare the offset with the
/// current safe area so the search drawer does not set the initial title size.
struct ListTitle: ViewModifier {
    let title: String
    @Binding var compact: Bool
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    func body(content: Content) -> some View {
        content
            .navigationTitle(title)
            .toolbarTitleDisplayMode(compact ? .inline : .inlineLarge)
            .onScrollGeometryChange(for: ListPosition.self) { geometry in
                ListPosition(distance: geometry.contentOffset.y + geometry.contentInsets.top)
            } action: { _, position in
                let next = position.compact(previous: compact)
                guard next != compact else { return }
                withAnimation(reduceMotion ? nil : .smooth(duration: 0.22)) {
                    compact = next
                }
            }
    }
}

struct NovaView: View {
    @Bindable var desk: PhoneDesk
    let pair: (PairMode) -> Void
    @State private var scope = ChatScope()
    @State private var searching = false
    @FocusState private var searchFocus: Bool
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.dynamicTypeSize) private var size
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
                    let title = desk.pairing ? "Pairing…" : "Pair a computer"
                    ViewThatFits(in: .horizontal) {
                        Label(title, systemImage: "qrcode.viewfinder").fixedSize()
                        Text(title)
                            .lineLimit(nil)
                            .multilineTextAlignment(.center)
                            .fixedSize(horizontal: false, vertical: true)
                            .padding(.vertical, 8)
                    }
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
        let threads = scope.filter(desk.threads)
        var shown = Set<String>()
        let cards: [Entry] = desk.needs.compactMap { question in
            guard let session = threads.first(where: { $0.id == question.thread }),
                  question.row.ask != nil else { return nil }
            let first = shown.insert(session.id).inserted
            return Entry(id: first ? .session(session.id) : .additionalQuestion(question.id),
                         session: session, question: question)
        }
        let others = threads.filter { !shown.contains($0.id) }
        return cards + ChatScope.ordered(others).map { Entry(id: .session($0.id), session: $0, question: nil) }
    }

    private var movement: Animation {
        reduceMotion ? .easeOut(duration: 0.15) : .smooth(duration: 0.23)
    }

    @State private var minimized = false

    private var sessions: some View {
        VStack(spacing: 0) {
            page.modifier(ReadingEdges())
            dock
        }
        .background((ultra ? Ink.ultra : Ink.page).ignoresSafeArea())
        .onChange(of: desk.section) { _, _ in minimized = false }
    }

    @ViewBuilder private var page: some View {
        Group {
            switch desk.section {
            case .chats:
                sessionList.modifier(ListTitle(title: "Chats", compact: $minimized))
                    .toolbar {
                        if let nova = desk.nova {
                            ToolbarItem(placement: .topBarTrailing) {
                                Button { desk.open(nova) } label: { NovaFace().frame(width: 26, height: 26) }
                                    .accessibilityLabel("Nova")
                                    .disabled(desk.locked)
                            }
                        }
                        ToolbarItem(placement: .topBarTrailing) {
                            Button(searching ? "Close search" : "Search chats",
                                   systemImage: searching ? "xmark" : "magnifyingglass") {
                                withAnimation(movement) {
                                    searching.toggle()
                                    if !searching { scope.query = "" }
                                }
                            }
                            .accessibilityIdentifier("chats.search")
                        }
                    }
                    .safeAreaInset(edge: .top, spacing: 0) {
                        if searching { searchField }
                    }
            case .inbox:
                InboxView(desk: desk, compact: $minimized)
            case .usage:
                UsageView(desk: desk, compact: $minimized)
            case .settings:
                SettingsView(desk: desk, compact: $minimized, pair: pair)
            }
        }
    }

    private var dock: some View {
        SessionDock(desk: desk, minimized: minimized)
    }

    private var searchField: some View {
        HStack {
            Image(systemName: "magnifyingglass").accessibilityHidden(true)
            TextField("Search chats", text: $scope.query)
                .accessibilityIdentifier("chats.query")
                .focused($searchFocus)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .submitLabel(.search)
                .onAppear { searchFocus = true }
            if !scope.query.isEmpty {
                Button("Clear search", systemImage: "xmark.circle.fill") { scope.query = "" }
                    .labelStyle(.iconOnly)
                    .frame(minWidth: 44, minHeight: 44)
            }
        }
        .modifier(InputSurface())
        .padding(.horizontal, 16)
        .padding(.bottom, 6)
    }

    private var sessionList: some View {
        let shown = entries
        return List {
            Section {
                if scope.hasFilters(for: desk.threads) {
                    ChatFilters(threads: desk.threads, scope: $scope)
                        .listRowInsets(EdgeInsets())
                        .listRowSeparator(.hidden)
                        .listRowBackground(Color.clear)
                }
                if shown.isEmpty && scope != ChatScope() {
                    ContentUnavailableView {
                        Label("No matching chats", systemImage: "magnifyingglass")
                    } actions: {
                        Button("Clear filters") { scope = ChatScope() }
                            .buttonStyle(.glass)
                    }
                    .listRowSeparator(.hidden)
                    .listRowBackground(Color.clear)
                }
                if shown.contains(where: { $0.question != nil || $0.session.state == "asks" }) {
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

        }
        .animation(movement, value: desk.needs.map(\.id))
        .animation(movement, value: desk.threads.map(\.id))
        .background((ultra ? Ink.ultra : Ink.page).ignoresSafeArea())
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
        VStack(alignment: .leading, spacing: 10) {
            Button { desk.open(need.thread) } label: {
                QuestionHeader(name: session.name, computer: session.computer, connection: session.connectionLabel)
            }
            .buttonStyle(.plain)
            .disabled(desk.locked)
            Question(row: need.row, ask: ask, choices: need.row.choices ?? [], desk: desk, homeThread: need.thread)
                .id(ask)
            if need.row.choices?.isEmpty != false {
                Button { desk.open(need.thread, answering: ask) } label: {
                    Text("Write an answer").frame(minHeight: 44)
                }
                .buttonStyle(.plain)
                .accessibilityHint(need.row.text ?? "")
                .disabled(desk.locked)
            }
        }
        .modifier(QuestionCard())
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
            if let action = session.settleAction {
                Button(action.settled == true ? "Settle" : "Bring back",
                       systemImage: action.settled == true ? "archivebox" : "tray.and.arrow.up") {
                    desk.press(action)
                }
            }
            if session.state == "working" {
                Button("Stop", systemImage: "stop.fill", role: .destructive) {
                    desk.press(.init(action: .stopHome, thread: session.id))
                }
            }
        }
        .contextMenu {
            if session.canManage == true {
                Button(session.pinned == true ? "Unpin" : "Pin", systemImage: "pin") {
                    desk.press(.init(action: .pin, thread: session.id, pinned: session.pinned != true))
                }
            }
        }
    }
}

private struct ChatFilters: View {
    let threads: [Session]
    @Binding var scope: ChatScope

    var body: some View {
        let projects = choices(\.project)
        let computers = choices(\.computer)
        let agents = choices(\.agent)
        ScrollView(.horizontal) {
            GlassEffectContainer(spacing: 4) {
                HStack(spacing: 8) {
                    filter("All projects", projects, $scope.project)
                    filter("All computers", computers, $scope.computer)
                    filter("All agents", agents, $scope.agent)
                }
                .padding(.horizontal, 18)
                .padding(.vertical, 4)
            }
        }
        .scrollIndicators(.hidden)
    }

    private func choices(_ key: KeyPath<Session, String?>) -> [String] {
        Set(threads.compactMap { $0[keyPath: key] }.filter { !$0.isEmpty })
            .sorted { $0.localizedStandardCompare($1) == .orderedAscending }
    }

    @ViewBuilder private func filter(_ title: String, _ names: [String], _ selection: Binding<String?>) -> some View {
        if names.count > 1 || selection.wrappedValue != nil {
            Menu {
                Picker(title, selection: selection) {
                    Text(title).tag(nil as String?)
                    ForEach(names, id: \.self) { Text($0).tag(Optional($0)) }
                }
            } label: {
                HStack(spacing: 5) {
                    Text(selection.wrappedValue ?? title)
                    Image(systemName: "chevron.down").imageScale(.small)
                }
                .font(.subheadline.weight(.medium))
                .foregroundStyle(selection.wrappedValue == nil ? Ink.quiet : Ink.words)
            }
            .buttonStyle(.glass)
            .frame(minHeight: 44)
        }
    }
}
