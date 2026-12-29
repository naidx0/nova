import SwiftUI

struct InboxView: View {
    let desk: PhoneDesk
    @AppStorage("ultraDark") private var ultra = false

    var body: some View {
        List {
            if let inbox = desk.inbox {
                ForEach(inbox.rows) { row in
                    let question = row.questionThread != nil
                    let inset: CGFloat = question ? 0 : 10
                    Group {
                        if question {
                            InboxLine(row: row, desk: desk).modifier(QuestionCard())
                        } else {
                            InboxLine(row: row, desk: desk)
                        }
                    }
                    .listRowBackground(Color.clear)
                    .listRowSeparator(.hidden)
                    .listRowInsets(EdgeInsets(top: inset, leading: 20, bottom: inset, trailing: 20))
                }
            }
        }
        .listStyle(.plain)
        .scrollEdgeEffectStyle(.hard, for: .top)
        .scrollContentBackground(.hidden)
        .background((ultra ? Ink.ultra : Ink.page).ignoresSafeArea())
        .overlay {
            if desk.inbox?.rows.isEmpty != false {
                ContentUnavailableView(desk.inbox == nil ? desk.reach : "All caught up",
                                       systemImage: "tray")
            }
        }
        .modifier(ListTitle(title: "Inbox"))
    }
}

private struct Choice: Identifiable {
    let id = UUID()
    let row: InboxRow
    let button: InboxButton
}

private struct InboxLine: View {
    let row: InboxRow
    let desk: PhoneDesk
    @Environment(\.dynamicTypeSize) private var size
    @State private var writing: Choice?
    @State private var confirming: Choice?

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            if let kind = row.groupTitle {
                if let open = row.open {
                    Button { turn() } label: {
                        HStack {
                            groupTitle(kind)
                            Image(systemName: open ? "chevron.down" : "chevron.right")
                        }
                    }
                    .accessibilityValue(open ? "Expanded" : "Collapsed")
                } else {
                    groupTitle(kind)
                }
            } else if let just = row.just {
                Text(row.heading).font(.headline)
                let layout = size.isAccessibilitySize ? AnyLayout(VStackLayout(alignment: .leading)) : AnyLayout(HStackLayout())
                layout {
                    Label(row.chose == "Taken off this list" ? "Cleared" : row.chose ?? "", systemImage: "checkmark")
                        .foregroundStyle(Ink.working)
                    if !size.isAccessibilitySize { Spacer() }
                    if row.undo == true {
                        Button("Undo") { desk.press(.init(action: .undo, just: just)) }
                            .frame(minHeight: 44)
                    }
                }
            } else {
                Button { turn() } label: {
                    if let id = row.questionThread {
                        let session = desk.threads.first { $0.id == id }
                        QuestionHeader(name: session?.name ?? row.notice?.who ?? row.who ?? "Needs you",
                                       computer: session?.computer)
                    } else {
                        header
                    }
                }
                .accessibilityIdentifier("inbox.row")
                .accessibilityValue(row.card == nil && row.conversation == nil ? "Collapsed" : "Expanded")
                if row.questionThread != nil {
                    Text(row.heading).font(.headline)
                    if let notice = row.notice, !notice.more.isEmpty {
                        Text(notice.more)
                            .font(notice.runs ? .body.monospaced() : .body)
                            .fixedSize(horizontal: false, vertical: true)
                            .textSelection(.enabled)
                    }
                }
                if let conversation = row.conversation {
                    ForEach(conversation) { entry in
                        VStack(alignment: .leading, spacing: 4) {
                            Text(entry.mine ? "You" : entry.who).font(.footnote).foregroundStyle(Ink.quiet)
                            Text(entry.text).textSelection(.enabled)
                        }
                        .accessibilityElement(children: .combine)
                    }
                }
                if let card = row.card { InboxDetails(card: card) }
                if busy {
                    ProgressView("On its way")
                } else {
                    ForEach(Array(row.choices.enumerated()), id: \.offset) { _, action in
                        toggle(action)
                    }
                    if row.choices.contains(where: { $0.ticked == true }), let seen = row.seen {
                        Button {
                            desk.press(.init(action: .ticked, at: row.at, seen: seen))
                        } label: { mainLabel("Answer") }
                        .buttonStyle(.glassProminent)
                        .tint(.white)
                    }
                    ForEach(Array(row.options.enumerated()), id: \.offset) { _, option in
                        Button { choose(option) } label: {
                            VStack(alignment: .leading, spacing: 3) {
                                Text(option.label)
                                if let note = option.note, !note.isEmpty {
                                    Text(note).font(.footnote).foregroundStyle(Ink.quiet)
                                }
                            }
                            .multilineTextAlignment(.leading)
                            .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                        }
                        .buttonStyle(.glass)
                        .accessibilityIdentifier("inbox.option")
                    }
                    if let action = row.primary {
                        if let deny = row.alternative {
                            PermissionButtons(allow: action.label, deny: deny.label,
                                              allowID: "inbox.action", denyID: "inbox.deny") { index in
                                choose(index == 0 ? action : deny)
                            }
                        } else {
                            primary(action)
                        }
                    }
                }
            }
        }
        .buttonStyle(.plain)
        .contentShape(Rectangle())
        .swipeActions(edge: .trailing, allowsFullSwipe: false) { alternatives }
        .contextMenu { alternatives }
        .accessibilityActions { alternatives }
        .disabled(desk.locked)
        .sensoryFeedback(.success, trigger: row.just) { $0 == nil && $1 != nil }
        .sheet(item: $writing) { choice in
            InboxWriting(choice: choice, desk: desk)
                .presentationDetents([.medium, .large])
        }
        .confirmationDialog("This can’t be undone.", isPresented: Binding(
            get: { confirming != nil }, set: { if !$0 { confirming = nil } }
        ), titleVisibility: .visible, presenting: confirming) { choice in
            Button(choice.button.label, role: .destructive) {
                if let command = choice.button.command(in: choice.row, confirmed: true) {
                    desk.press(command)
                }
            }
            .accessibilityIdentifier("inbox.confirm")
            Button("Cancel", role: .cancel) {}
        }
    }

    private func turn() {
        desk.press(row.tap)
    }

    private func groupTitle(_ title: String) -> some View {
        HStack {
            Text(title).font(.headline).accessibilityAddTraits(.isHeader)
            Spacer()
            if let count = row.count { Text(count, format: .number).foregroundStyle(Ink.quiet) }
        }
        .frame(minHeight: 44)
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: 5) {
            if let source = row.card?.from ?? row.notice?.who ?? row.who, !source.isEmpty {
                Text(source).font(.footnote).foregroundStyle(Ink.quiet)
            }
            Text(row.heading).font(.body.weight(.medium))
            if let place = row.notice?.place, !place.isEmpty {
                Text(place).font(.subheadline).foregroundStyle(Ink.quiet)
            }
            if row.card == nil, row.conversation?.isEmpty != false, let more = row.notice?.more ?? row.about, !more.isEmpty {
                Text(more).font(row.notice?.runs == true ? .subheadline.monospaced() : .subheadline)
                    .lineLimit(size.isAccessibilitySize || row.notice != nil ? nil : 2)
                    .foregroundStyle(Ink.quiet)
            }
        }
        .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }

    private var busy: Bool { row.goes == true || row.card?.busy == true }

    private func choose(_ action: InboxButton) {
        let choice = Choice(row: row, button: action)
        if action.writes != nil { writing = choice }
        else if action.final == true { confirming = choice }
        else if let command = action.command(in: row) { desk.press(command) }
    }

    @ViewBuilder private var alternatives: some View {
        if !busy {
            ForEach(Array(row.secondary.enumerated()), id: \.offset) { _, action in
                if let address = action.url, let url = URL(string: address) {
                    Link(action.label, destination: url)
                } else {
                    Button(action.label) { choose(action) }
                        .disabled(action.elsewhere == true || desk.locked)
                }
            }
        }
    }

    private func mainLabel(_ title: String) -> some View {
        Text(title)
            .font(.body.weight(.semibold))
            .multilineTextAlignment(.center)
            .frame(minWidth: 88, minHeight: 44)
            .foregroundStyle(.black)
    }

    @ViewBuilder private func primary(_ action: InboxButton) -> some View {
        if let address = action.url, let url = URL(string: address) {
            Link(destination: url) { mainLabel(action.label) }
                .buttonStyle(.glassProminent)
                .tint(.white)
        } else {
            Button { choose(action) } label: { mainLabel(action.label) }
                .buttonStyle(.glassProminent)
                .tint(.white)
                .disabled(action.elsewhere == true)
                .accessibilityIdentifier("inbox.action")
        }
        if action.elsewhere == true {
            Text("On your computer").font(.footnote).foregroundStyle(Ink.quiet)
        } else if let note = action.note, !note.isEmpty {
            Text(note).font(.footnote).foregroundStyle(Ink.quiet)
        }
    }

    private func toggle(_ action: InboxButton) -> some View {
        Button { choose(action) } label: {
            HStack {
                Image(systemName: action.ticked == true ? "checkmark.circle.fill" : "circle")
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 4) {
                    Text(action.label)
                    if let note = action.note, !note.isEmpty {
                        Text(note).font(.footnote).foregroundStyle(Ink.quiet)
                    }
                }
            }
            .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
            .contentShape(Rectangle())
        }
        .accessibilityAddTraits(action.ticked == true ? .isSelected : [])
        .accessibilityIdentifier("inbox.choice")
    }
}

private struct InboxDetails: View {
    let card: InboxCard

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if !card.why.joined().isEmpty { Text(card.why.joined()) }
            ForEach(Array(card.speaks.enumerated()), id: \.offset) { _, words in Text(words) }
            if let contents = card.shows {
                if let command = contents.command { Text(command).font(.body.monospaced()) }
                if let words = contents.words { Text(words) }
                if let by = contents.by { Text(by).foregroundStyle(Ink.quiet) }
                if let answer = contents.answer { Text(answer.joined(separator: "\n")) }
                if let many = contents.many {
                    ForEach(Array(many.enumerated()), id: \.offset) { _, item in
                        let name = item.prefix(2).compactMap { $0 }.joined(separator: " ")
                        if item.count > 2, let link = item[2], let url = URL(string: link) {
                            Link(name, destination: url).frame(minHeight: 44)
                        } else {
                            Text(name)
                        }
                    }
                }
            }
            if !card.came.isEmpty { Text(card.came).foregroundStyle(Ink.quiet) }
        }
        .textSelection(.enabled)
    }
}

private struct InboxWriting: View {
    let choice: Choice
    let desk: PhoneDesk
    @State private var text: String
    @FocusState private var focused: Bool
    @Environment(\.dismiss) private var dismiss

    init(choice: Choice, desk: PhoneDesk) {
        self.choice = choice
        self.desk = desk
        _text = State(initialValue: choice.button.writes?.first ?? "")
    }

    var body: some View {
        NavigationStack {
            TextEditor(text: $text)
                .focused($focused)
                .padding()
                .accessibilityLabel("Reply")
                .accessibilityIdentifier("inbox.reply")
                .onAppear { focused = true }
                .navigationTitle(choice.row.heading)
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("Cancel") { dismiss() }
                    }
                    ToolbarItem(placement: .bottomBar) {
                        Button(choice.button.writes?.last ?? "Send") {
                            if let command = choice.button.command(in: choice.row, text: text), desk.press(command) {
                                dismiss()
                            }
                        }
                        .buttonStyle(.glassProminent)
                        .disabled(desk.locked || text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                        .accessibilityIdentifier("inbox.send")
                    }
                }
        }
    }
}
