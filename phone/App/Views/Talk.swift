import SwiftUI

struct Talk: View {
    let desk: PhoneDesk
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var follows = true
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var reading = false
    @State private var correctedRevision: UInt64?
    @State private var position = ScrollPosition(idType: String.self)
    @AppStorage("ultraDark") private var ultra = true

    private var offline: Bool { desk.session?.reach == "Away" || desk.reach == "Away" }

    private var title: String { desk.places == nil ? desk.session?.name ?? "Nova" : "New chat" }

    // A principal toolbar view replaces the title, but iOS keeps the
    // navigation subtitle below it unless we clear it explicitly.
    private var showsIdentity: Bool {
        desk.places == nil && desk.session != nil && typeSize <= .xLarge
    }

    private var emptyDraft: Bool { desk.places != nil && desk.rows.isEmpty && !desk.older }

    private var subtitle: Text {
        if emptyDraft { return Text("") }
        if let places = desk.places {
            return Text(verbatim: [places.computer, places.project].compactMap { $0 }.joined(separator: ", "))
        }
        let session = desk.session
        let state: String
        if session?.state == "asks" {
            state = "Needs you"
        } else if let words = session?.stands, !words.isEmpty {
            state = words
        } else if session?.state == "working" {
            state = "Working"
        } else {
            state = "Resting"
        }
        guard let computer = session?.computer else { return Text(state) }
        let location = [computer, session?.project].compactMap { $0 }.joined(separator: ", ")
        return Text("\(state) on \(location)")
    }

    var body: some View {
        VStack(spacing: 0) {
            if offline || desk.saved {
                Text(offline ? "Offline" : "Saved messages")
                    .font(.footnote).foregroundStyle(Ink.quiet)
                    .padding(.vertical, 6)
            }
            transcript
        }
        .background((ultra ? Ink.ultra : Ink.page).ignoresSafeArea())
        .navigationTitle(title)
        .navigationBarTitleDisplayMode(.inline)
        .navigationSubtitle(showsIdentity ? Text("") : subtitle)
        .toolbar {
            if showsIdentity, let session = desk.session {
                ToolbarItem(placement: .principal) {
                    HStack(spacing: 9) {
                        if desk.current == desk.nova {
                            NovaFace(lookingUp: desk.locked)
                                .frame(width: 26, height: 26)
                                .accessibilityHidden(true)
                        } else {
                            NovaGlyph("chat", size: 23)
                        }
                        VStack(alignment: .leading, spacing: 0) {
                            Text(verbatim: title).font(.subheadline.weight(.semibold))
                            HStack(spacing: 4) {
                                DeviceSign(name: session.deviceSign)
                                subtitle.font(.caption2)
                            }
                            .foregroundStyle(Ink.quiet)
                        }
                        .lineLimit(1)
                        .fixedSize(horizontal: false, vertical: true)
                    }
                    .padding(.horizontal, 14)
                    .padding(.vertical, 5)
                    .frame(maxWidth: 248)
                    .modifier(FloatingSurface(shape: Capsule()))
                    .accessibilityElement(children: .combine)
                    .accessibilityAddTraits(.isHeader)
                }
            }
            if let places = desk.places, let thread = desk.current {
                ToolbarItem(placement: .topBarTrailing) {
                    WorkDestination(desk: desk, places: places, thread: thread)
                }
            }
        }
    }

    // Measure the visible transcript above the composer and keyboard.
    private nonisolated func distanceToEnd(_ geometry: ScrollGeometry) -> CGFloat {
        geometry.contentSize.height + geometry.contentInsets.bottom
            - geometry.contentOffset.y - geometry.containerSize.height
    }

    private func followTail() {
        #if NOVA_WALK && targetEnvironment(simulator)
        FrameProbe.measure(.followTail) { position.scrollTo(edge: .bottom) }
        #else
        position.scrollTo(edge: .bottom)
        #endif
    }

    @ViewBuilder private var messageRows: some View {
        if typeSize.isAccessibilitySize {
            VStack(alignment: .leading, spacing: 5) {
                Text(title).font(.headline)
                subtitle.font(.subheadline).foregroundStyle(Ink.words)
            }
            .accessibilityElement(children: .combine)
            .accessibilityAddTraits(.isHeader)
        }
        if desk.older {
            Button("Earlier messages") {
                desk.press(.init(action: .older, thread: desk.current))
            }
            .disabled(desk.locked)
        }
        let transcript = Transcript(rows: desk.rows)
        let newest = transcript.newest
        ForEach(transcript.rows) { row in
            TalkItem(row: row, desk: desk, newest: row.id == newest).equatable()
                .transition(reduceMotion || row.by != "you" ? .opacity :
                    .asymmetric(insertion: .move(edge: .bottom).combined(with: .opacity), removal: .opacity))
        }
    }

    private var messages: some View {
        // Keep the short, changing end of a conversation measurable even as
        // the keyboard leaves. Older, paged-in history stays lazy.
        Group {
            if desk.rows.count > 32 {
                LazyVStack(alignment: .leading, spacing: 20) { messageRows }
            } else {
                VStack(alignment: .leading, spacing: 20) { messageRows }
            }
        }
        .animation(reduceMotion ? .easeOut(duration: 0.14) : .smooth(duration: 0.23), value: desk.sentFeedback)
        .padding(.horizontal, 18)
        .padding(.top, 16)
        .padding(.bottom, 14) // Keep the last line clear of the bottom fade.
    }

    private var transcript: some View {
        VStack(spacing: 8) {
            ScrollView {
                if emptyDraft, let places = desk.places, let thread = desk.current {
                    NewChatPrompt(desk: desk, places: places, thread: thread)
                } else {
                    messages
                }
            }
            .scrollPosition($position)
            .defaultScrollAnchor(desk.rows.isEmpty ? .top : .bottom, for: .initialOffset)
            .defaultScrollAnchor(emptyDraft ? .center : .top, for: .alignment)
            // Only a gesture changes the reader's intent. A large burst of text can put the
            // bottom hundreds of points away without the person ever moving their finger.
            .defaultScrollAnchor(!desk.rows.isEmpty && follows && !reading ? .bottom : nil, for: .sizeChanges)
            .onScrollPhaseChange { _, phase, context in
                if phase == .interacting {
                    #if NOVA_WALK && targetEnvironment(simulator)
                    ArchiveProbe.start(rows: desk.rows, offset: context.geometry.contentOffset.y)
                    #endif
                    reading = true
                } else if phase == .idle && reading {
                    #if NOVA_WALK && targetEnvironment(simulator)
                    ArchiveProbe.stop(rows: desk.rows, offset: context.geometry.contentOffset.y)
                    #endif
                    let view = context.geometry
                    follows = distanceToEnd(view) < 28
                    reading = false
                }
            }
            // Reaffirm the edge when a turn finishes and the composer, copy
            // control and final paragraphs change height in the same transaction.
            .onChange(of: desk.running) { _, running in
                if !running, follows, !reading, !desk.rows.isEmpty { followTail() }
            }
            // At the largest type the lazy stack can alternate between two
            // height estimates. A geometry correction must never schedule
            // its own next scroll. Keyboard changes use the size anchor.
            .onScrollGeometryChange(for: CGFloat?.self) { geometry in
                guard distanceToEnd(geometry) > 2 else { return nil }
                return (geometry.contentSize.height + geometry.contentInsets.bottom
                        - geometry.containerSize.height).rounded()
            } action: { _, target in
                guard target != nil, !desk.rows.isEmpty, follows, !reading,
                      correctedRevision != desk.transcriptRevision else { return }
                correctedRevision = desk.transcriptRevision
                followTail()
            }
            .scrollDismissesKeyboard(.interactively)
            .scrollEdgeEffectStyle(.hard, for: .top)
            .modifier(ReadingEdges())
            VStack(alignment: .trailing, spacing: 8) {
                if !follows {
                    Button("Latest message", systemImage: "arrow.down") {
                        reading = false
                        follows = true
                        withAnimation(reduceMotion ? nil : .smooth(duration: 0.25)) {
                            followTail()
                        }
                    }
                    .labelStyle(.iconOnly)
                    .buttonStyle(.glass)
                    .buttonBorderShape(.circle)
                    .controlSize(.large)
                    .padding(.trailing, 12)
                    .accessibilityIdentifier("talk.latest")
                }
                Composer(desk: desk)
            }
            .layoutPriority(1)
        }
    }
}

private struct TalkItem: View, Equatable {
    nonisolated static func == (lhs: TalkItem, rhs: TalkItem) -> Bool {
        lhs.row == rhs.row && lhs.desk === rhs.desk && lhs.newest == rhs.newest
    }

    let row: TalkRow
    let desk: PhoneDesk
    let newest: Bool
    @State private var selecting = false

    var body: some View {
        #if NOVA_WALK && targetEnvironment(simulator)
        let _ = FrameProbe.rendered(row)
        #endif
        VStack(alignment: .leading, spacing: 10) {
            if let ask = row.ask {
                Question(row: row, ask: ask, choices: row.choices ?? [], desk: desk).id(ask)
            } else if let text = row.text {
                message(text)
            } else if row.fold != nil || row.line != nil || row.verb != nil {
                WorkStep(row: row, desk: desk)
            } else if let job = row.job {
                Label([job, row.result].compactMap { $0 }.joined(separator: ", "),
                      systemImage: "person.2").font(.subheadline)
            } else if let asked = row.asked {
                VStack(alignment: .leading, spacing: 6) {
                    Text(asked)
                    if let wants = row.wants { Text(wants).monospaced() }
                    if let answer = row.answer { Label(answer, systemImage: "checkmark") }
                }
                .font(.subheadline).foregroundStyle(Ink.quiet)
            } else if let name = row.name {
                Label(name, systemImage: "doc")
            }
            if let passes = row.passed {
                PassedMessages(row: row, passes: passes, desk: desk)
            }
            if let files = row.files, !files.isEmpty {
                FileSummary(files: files)
            }
            if let made = row.made {
                ForEach(Array(made.enumerated()), id: \.offset) { _, item in
                    ArtifactPreview(row: row, item: item, desk: desk)
                }
            }
            if let note = row.note, !note.isEmpty {
                Text(note).font(.footnote).foregroundStyle(Ink.quiet)
            }
        }
    }

    @ViewBuilder
    private func message(_ text: String) -> some View {
        if row.by == "you" {
            if !text.isEmpty {
                Text(verbatim: text)
                    .textSelection(.enabled)
                    .padding(14)
                    .background(Ink.raised, in: .rect(cornerRadius: 18))
                    .frame(maxWidth: .infinity, alignment: .trailing)
                    .accessibilityIdentifier("sent." + row.id)
            }
        } else {
            if let from = row.from { Text(from).font(.subheadline).foregroundStyle(Ink.quiet) }
            let content = AnswerText(text: text, rowID: row.id, markdown: row.md == true,
                                     live: row.live, paragraphs: row.paragraphs)
                .foregroundStyle(Ink.answer)
            if row.md == true {
                content
                    .contextMenu {
                        Button("Copy", systemImage: "doc.on.doc") { UIPasteboard.general.string = text }
                        Button("Select text", systemImage: "selection.pin.in.out") { selecting = true }
                        ShareLink(item: text)
                    }
                    .sheet(isPresented: $selecting) {
                        NavigationStack {
                            ScrollView {
                                Text(verbatim: text).textSelection(.enabled).padding()
                            }
                            .navigationTitle("Select text")
                            .navigationBarTitleDisplayMode(.inline)
                            .toolbar { Button("Done") { selecting = false } }
                        }
                        .modifier(NovaSheetGlass())
                    }
                if newest && row.live == false { CopyAnswer(text: text) }
            } else {
                content.textSelection(.enabled)
            }
        }
    }
}

/// One permission layout across Home, the conversation and the Inbox.
struct PermissionButtons: View {
    let allow, deny, allowID, denyID: String
    let choose: (Int) -> Void
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        if size.isAccessibilitySize {
            // The system pill in a List reserves one line even when its
            // label wraps. Let each full-size label determine the hit area.
            VStack(spacing: 10) {
                Button { choose(0) } label: {
                    title(allow)
                        .padding(.vertical, 10)
                        .foregroundStyle(Ink.onWhite)
                        .background(Ink.words, in: .rect(cornerRadius: Ink.boxRadius))
                        .contentShape(Rectangle())
                }
                .accessibilityIdentifier(allowID)
                Button { choose(1) } label: {
                    title(deny)
                        .padding(.vertical, 10)
                        .foregroundStyle(Ink.words)
                        .modifier(FloatingSurface(shape: RoundedRectangle(cornerRadius: Ink.boxRadius), interactive: true))
                        .contentShape(Rectangle())
                }
                .accessibilityIdentifier(denyID)
            }
            .buttonStyle(.plain)
            .fixedSize(horizontal: false, vertical: true)
        } else {
            HStack(spacing: 10) {
                Button { choose(0) } label: { title(allow) }
                    .buttonStyle(.glassProminent)
                    .tint(.white)
                    .foregroundStyle(.black)
                    .accessibilityIdentifier(allowID)
                Button { choose(1) } label: { title(deny) }
                    .buttonStyle(.glass)
                    .accessibilityIdentifier(denyID)
            }
        }
    }

    private func title(_ label: String) -> some View {
        Text(label)
            .font(.body.weight(.medium))
            .multilineTextAlignment(.center)
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, minHeight: 44)
    }
}

struct Question: View {
    let row: TalkRow
    let ask: String
    let choices: [String]
    let desk: PhoneDesk
    var homeThread: String?
    @State private var picks = Set<Int>()

    private func answer(_ indexes: [Int]) {
        if let thread = homeThread {
            desk.press(.init(action: .answerHome, thread: thread, ask: ask, picks: indexes))
        } else if row.many == true {
            desk.press(.init(action: .picks, thread: desk.current, ask: ask, picks: indexes))
        } else if let index = indexes.first {
            desk.press(.init(action: .choose, thread: desk.current, ask: ask, index: index))
        }
    }

    private var writing: Bool {
        desk.composing?.answers(thread: homeThread ?? desk.current, ask: ask) == true
    }

    var body: some View {
        Group {
            if homeThread == nil {
                contents
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.top, 10)
                    .modifier(QuestionCard())
            } else {
                contents
            }
        }
        .onChange(of: writing, initial: true) { _, active in
            if active { picks.removeAll() }
        }
    }

    private var contents: some View {
        VStack(alignment: .leading, spacing: 12) {
            Label {
                Text(row.text ?? "Needs you")
                    .font(.headline).foregroundStyle(Ink.words)
                    .lineLimit(nil).fixedSize(horizontal: false, vertical: true)
            } icon: {
                if homeThread == nil { Image(systemName: "questionmark.circle.fill").foregroundStyle(Ink.ask) }
            }
            if let why = row.why, !why.isEmpty { Text(why) }
            if let wants = row.wants, !wants.isEmpty {
                Text(wants).font(.body.monospaced())
                    .lineLimit(nil)
                    .fixedSize(horizontal: false, vertical: true)
                    .textSelection(.enabled)
            }
            if row.wants != nil && choices.count == 2 {
                PermissionButtons(allow: choices[0], deny: choices[1],
                                  allowID: homeThread == nil ? choices[0] : "home." + choices[0].lowercased(),
                                  denyID: homeThread == nil ? choices[1] : "home." + choices[1].lowercased()) { index in
                    answer([index])
                }
            } else {
                ForEach(choices.indices, id: \.self) { index in
                    Button {
                        if row.many == true {
                            if !picks.insert(index).inserted { picks.remove(index) }
                        } else {
                            answer([index])
                        }
                    } label: {
                        QuestionChoice(number: index + 1, title: choices[index],
                                       note: row.notes.flatMap { $0.indices.contains(index) ? $0[index] : nil },
                                       selected: row.many == true ? !writing && picks.contains(index) : nil)
                    }
                    .disabled(writing)
                    .accessibilityIdentifier(homeThread == nil ? choices[index] : "home." + choices[index].lowercased())
                    .accessibilityAddTraits(!writing && picks.contains(index) ? .isSelected : [])
                }
            }
            if row.many == true && !choices.isEmpty && !writing {
                Button {
                    answer(picks.sorted())
                } label: {
                    Text("Answer").font(.headline)
                        .frame(maxWidth: .infinity, minHeight: 44)
                }
                .disabled(picks.isEmpty)
            }
        }
        .buttonStyle(.plain)
        .multilineTextAlignment(.leading)
        .disabled(desk.locked)
    }
}
