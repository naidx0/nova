import SwiftUI

struct InboxView: View {
    let desk: PhoneDesk
    @AppStorage("ultraDark") private var ultra = false

    var body: some View {
        List {
            if let inbox = desk.inbox {
                ForEach(inbox.rows) { row in
                    InboxLine(row: row, desk: desk)
                        .listRowBackground(Color.clear)
                }
            }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .background((ultra ? Ink.ultra : Ink.night).ignoresSafeArea())
        .overlay {
            if desk.inbox?.rows.isEmpty != false {
                ContentUnavailableView(desk.inbox == nil ? desk.reach : "All caught up",
                                       systemImage: "tray")
            }
        }
        .navigationTitle("Inbox")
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
    @State private var writing: Choice?
    @State private var confirming: Choice?

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            if let kind = row.kind {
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
                HStack {
                    Label(row.chose ?? "", systemImage: "checkmark").foregroundStyle(Ink.working)
                    Spacer()
                    if row.undo == true {
                        Button("Undo") { desk.press(.init(action: .undo, just: just)) }
                            .frame(minHeight: 44)
                    }
                }
            } else {
                if row.talk != nil {
                    header
                } else {
                    Button { turn() } label: { header }
                        .accessibilityIdentifier("inbox.row")
                        .accessibilityValue(row.card == nil ? "Collapsed" : "Expanded")
                }
                if let card = row.card { InboxDetails(card: card) }
                if row.goes == true || row.card?.busy == true {
                    ProgressView("On its way")
                } else {
                    ForEach(Array(row.actions.enumerated()), id: \.offset) { _, action in
                        control(action)
                    }
                    if row.actions.contains(where: { $0.ticked == true }), let seen = row.seen {
                        Button("Answer") { desk.press(.init(action: .ticked, at: row.at, seen: seen)) }
                            .frame(minHeight: 44).foregroundStyle(Ink.ask)
                    }
                }
            }
        }
        .padding(.vertical, 6)
        .buttonStyle(.plain)
        .disabled(desk.locked)
        .sensoryFeedback(.success, trigger: row.just) { $0 == nil && $1 != nil }
        .sheet(item: $writing) { choice in
            InboxWriting(choice: choice, desk: desk)
                .presentationDetents([.medium, .large])
        }
        .confirmationDialog("This can’t be undone.", isPresented: Binding(
            get: { confirming != nil }, set: { if !$0 { confirming = nil } }
        ), titleVisibility: .visible, presenting: confirming) { choice in
            Button(choice.button.words, role: .destructive) {
                if let command = choice.button.command(in: choice.row, confirmed: true) {
                    desk.press(command)
                }
            }
            .accessibilityIdentifier("inbox.confirm")
            Button("Cancel", role: .cancel) {}
        }
    }

    private func turn() {
        desk.press(.init(action: .turn, at: row.at))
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
                Text(source).font(.subheadline).foregroundStyle(Ink.quiet)
            }
            Text(row.heading).font(.headline)
            if let place = row.notice?.place, !place.isEmpty {
                Text(place).font(.subheadline).foregroundStyle(Ink.quiet)
            }
            if row.card == nil, let more = row.notice?.more ?? row.about, !more.isEmpty {
                Text(more).font(row.notice?.runs == true ? .body.monospaced() : .body)
                    .foregroundStyle(Ink.quiet)
            }
        }
        .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }

    @ViewBuilder private func control(_ action: InboxButton) -> some View {
        if let address = action.url, let url = URL(string: address) {
            Link(destination: url) {
                Label(action.words, systemImage: "arrow.up.right").frame(minHeight: 44)
            }
        } else {
            Button {
                let choice = Choice(row: row, button: action)
                if action.writes != nil { writing = choice }
                else if action.final == true { confirming = choice }
                else if let command = action.command(in: row) { desk.press(command) }
            } label: {
                HStack {
                    if let tick = action.ticked {
                        Image(systemName: tick ? "checkmark.circle.fill" : "circle")
                    }
                    VStack(alignment: .leading, spacing: 4) {
                        Text(action.words)
                        if action.elsewhere == true {
                            Text("On your computer").font(.footnote)
                        } else if let note = action.note, !note.isEmpty {
                            Text(note).font(.footnote).foregroundStyle(Ink.quiet)
                        }
                    }
                }
                .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                .contentShape(Rectangle())
                .foregroundStyle(action.main == true ? Ink.ask : Ink.words)
            }
            .disabled(action.elsewhere == true)
            .accessibilityAddTraits(action.ticked == true ? .isSelected : [])
            .accessibilityIdentifier("inbox.action")
        }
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
