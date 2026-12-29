import SwiftUI

struct Talk: View {
    let desk: PhoneDesk
    @State private var follows = true

    var body: some View {
        ScrollViewReader { reader in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 20) {
                    if desk.older {
                        Button("Earlier messages") {
                            desk.press(.init(action: .older, thread: desk.current))
                        }
                        .disabled(desk.locked)
                    }
                    ForEach(desk.rows) { row in
                        TalkItem(row: row, desk: desk)
                    }
                    Color.clear.frame(height: 1).id("talk.bottom")
                        .accessibilityHidden(true)
                }
                .padding(.horizontal, 18)
                .padding(.top, 16)
            }
            .defaultScrollAnchor(.bottom, for: .initialOffset)
            .defaultScrollAnchor(.top, for: .alignment)
            .onScrollGeometryChange(for: Bool.self) { geometry in
                geometry.contentSize.height - geometry.visibleRect.maxY < 40
            } action: { _, atBottom in
                follows = atBottom
            }
            .onChange(of: desk.revision) {
                if follows { reader.scrollTo("talk.bottom", anchor: .bottom) }
            }
            .scrollDismissesKeyboard(.interactively)
            .overlay(alignment: .bottomTrailing) {
                if !follows {
                    Button("Latest message", systemImage: "arrow.down") {
                        reader.scrollTo("talk.bottom", anchor: .bottom)
                    }
                    .labelStyle(.iconOnly).buttonStyle(.glass)
                    .controlSize(.large).padding(12)
                }
            }
        }
        .background(Ink.page.ignoresSafeArea())
        .safeAreaInset(edge: .bottom) { Composer(desk: desk) }
        .navigationTitle(desk.session?.name ?? "Nova")
        .navigationBarTitleDisplayMode(.inline)
        .navigationSubtitle([desk.session?.computer, desk.saved ? "Saved messages, " + desk.reach : desk.session?.reach ?? desk.reach]
            .compactMap { $0 }.joined(separator: ", "))
    }
}

private struct Composer: View {
    let desk: PhoneDesk
    @FocusState private var focused: Bool
    @State private var composing: ComposerTarget?
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        let layout = size.isAccessibilitySize ? AnyLayout(VStackLayout()) : AnyLayout(HStackLayout(alignment: .bottom))
        let address = composing ?? ComposerTarget(desk)
        VStack(alignment: .leading, spacing: 6) {
            if let prompt = address.prompt {
                Label(prompt, systemImage: "arrowshape.turn.up.left.fill")
                    .font(.footnote).foregroundStyle(Ink.ask).lineLimit(2)
                    .padding(.horizontal, 12)
            }
            GlassEffectContainer(spacing: 4) {
                controls(layout, address: address)
            }
        }
        .onChange(of: desk.text.isEmpty) { _, empty in
            if empty { composing = nil }
        }
        .padding(.horizontal, 12)
        .padding(.bottom, 8)
        .sensoryFeedback(.selection, trigger: desk.text.isEmpty) { !$0 && $1 && !focused }
    }

    private func controls(_ layout: AnyLayout, address: ComposerTarget) -> some View {
        layout {
            TextField(address.placeholder ?? "Message", text: Binding(get: { desk.text }, set: { value in
                if !desk.locked && desk.text.isEmpty && !value.isEmpty { composing = address }
                desk.edit(value)
            }), axis: .vertical)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .lineLimit(1...5)
                .padding(.horizontal, 16)
                .padding(.vertical, 10)
                .frame(minHeight: 48)
                .glassEffect(.regular, in: .rect(cornerRadius: 24))
                .focused($focused)
                .accessibilityIdentifier("message")
            HStack(spacing: 4) {
                if desk.running {
                    Button("Stop", systemImage: "stop.fill") {
                        desk.press(.init(action: .stop, thread: desk.current))
                    }
                    .tint(Ink.stopped)
                    Button("Steer", systemImage: "arrow.turn.up.right") { desk.send(steer: true) }
                        .disabled(desk.text.isEmpty)
                }
                Button {
                    address.send(on: desk)
                    focused = false
                } label: {
                    Label(address.ask == nil ? "Send" : "Answer", systemImage: "arrow.up")
                        .foregroundStyle(.black).fontWeight(.bold)
                }
                .buttonStyle(.glassProminent)
                .tint(.white)
                .disabled(desk.text.isEmpty)
                .accessibilityIdentifier("send")
            }
            .labelStyle(.iconOnly)
            .buttonStyle(.glass)
            .buttonBorderShape(.circle)
            .controlSize(.large)
            .disabled(desk.locked)
        }
    }
}

private struct TalkItem: View {
    let row: TalkRow
    let desk: PhoneDesk

    var body: some View {
        if let ask = row.ask {
            Question(row: row, ask: ask, choices: row.choices ?? [], desk: desk).id(ask)
        } else if let text = row.text {
            if row.by == "you" {
                Text(verbatim: text)
                    .textSelection(.enabled)
                    .padding(14)
                    .background(Ink.raised, in: .rect(cornerRadius: 18))
                    .frame(maxWidth: .infinity, alignment: .trailing)
                    .accessibilityIdentifier("sent." + row.id)
            } else {
                Text(verbatim: text)
                    .foregroundStyle(Ink.answer)
                    .textSelection(.enabled)
                    .accessibilityLabel(Text(verbatim: text))
                    .accessibilityIdentifier((row.md == true && row.live == false ? "reply." : "words.") + row.id)
            }
        } else if let fold = row.fold {
            Button {
                desk.press(.init(action: .unfold, thread: desk.current, row: row.id))
            } label: {
                Label(fold, systemImage: row.open == true ? "chevron.down" : "chevron.right")
            }
            .disabled(desk.locked)
        } else {
            VStack(alignment: .leading, spacing: 6) {
                ForEach(Array([row.asked, row.wants, row.answer, row.verb, row.thing, row.line, row.job,
                               row.result, row.note, row.out].compactMap { $0 }.enumerated()), id: \.offset) { item in
                    Text(verbatim: item.element)
                }
            }
            .font(.subheadline)
            .foregroundStyle(row.wrong == true ? Ink.stopped : Ink.quiet)
            .textSelection(.enabled)
        }
    }
}

private struct Question: View {
    let row: TalkRow
    let ask: String
    let choices: [String]
    let desk: PhoneDesk
    @State private var picks = Set<Int>()

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(row.text ?? "Needs you").font(.headline).foregroundStyle(Ink.ask)
            if let why = row.why, !why.isEmpty { Text(why) }
            if let wants = row.wants, !wants.isEmpty {
                Text(wants).font(.body.monospaced()).textSelection(.enabled)
            }
            ForEach(choices.indices, id: \.self) { index in
                Button {
                    if row.many == true {
                        if !picks.insert(index).inserted { picks.remove(index) }
                    } else {
                        desk.press(.init(action: .choose, thread: desk.current, ask: ask, index: index))
                    }
                } label: {
                    HStack {
                        if row.many == true {
                            Image(systemName: picks.contains(index) ? "checkmark.circle.fill" : "circle")
                                .accessibilityHidden(true)
                        }
                        VStack(alignment: .leading) {
                            Text(choices[index])
                            if let notes = row.notes, notes.indices.contains(index), !notes[index].isEmpty {
                                Text(notes[index]).font(.footnote)
                            }
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                    }
                    .frame(minHeight: 44)
                }
                .accessibilityAddTraits(picks.contains(index) ? .isSelected : [])
            }
            if row.many == true && !choices.isEmpty {
                Button("Answer") {
                    desk.press(.init(action: .picks, thread: desk.current, ask: ask, picks: picks.sorted()))
                }
                .disabled(picks.isEmpty)
            }
        }
        .buttonStyle(.glass)
        .disabled(desk.locked)
        .sensoryFeedback(.selection, trigger: picks)
    }
}
