import SwiftUI

struct Composer: View {
    let desk: PhoneDesk
    @FocusState private var focused: Bool
    @State private var composing: ComposerTarget?
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        let layout = size.isAccessibilitySize ? AnyLayout(VStackLayout(spacing: 4)) : AnyLayout(HStackLayout(alignment: .bottom))
        let address = composing ?? ComposerTarget(desk)
        VStack(alignment: .leading, spacing: 6) {
            if !desk.attachments.isEmpty || !desk.uploading.isEmpty {
                ScrollView(.horizontal) {
                    HStack {
                        ForEach(Array(desk.attachments.enumerated()), id: \.offset) { index, name in
                            Button {
                                desk.press(.init(action: .detach, thread: desk.current, name: name, n: index))
                            } label: {
                                Label(name, systemImage: "xmark.circle.fill").lineLimit(1)
                            }
                            .buttonStyle(.glass)
                            .accessibilityLabel("Remove " + name)
                            .disabled(desk.locked)
                        }
                        ForEach(Array(desk.uploading.enumerated()), id: \.offset) { _, name in
                            ProgressView(name).controlSize(.small)
                        }
                    }
                }
                .scrollIndicators(.hidden)
            }
            if let prompt = address.prompt {
                Label(prompt, systemImage: "arrowshape.turn.up.left.fill")
                    .font(.footnote).foregroundStyle(Ink.ask).lineLimit(2)
                    .padding(.horizontal, 12)
            }
            GlassEffectContainer(spacing: 4) {
                controls(layout, address: address)
            }
            NewWork(desk: desk)
        }
        .onChange(of: desk.places != nil, initial: true) { _, fresh in
            if fresh { focused = true }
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
            PhotoButton(desk: desk)
            TextField(address.placeholder ?? "Message", text: Binding(get: { desk.text }, set: { value in
                if !desk.locked && desk.text.isEmpty && !value.isEmpty { composing = address }
                desk.edit(value)
            }), axis: .vertical)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .lineLimit(1...6)
                .padding(.horizontal, 16)
                .padding(.vertical, 10)
                .frame(minHeight: 48)
                .glassEffect(.regular, in: .rect(cornerRadius: 24))
                .focused($focused)
                .accessibilityIdentifier("message")
            HStack(spacing: 4) {
                if desk.running && desk.text.isEmpty && desk.attachments.isEmpty {
                    Button("Stop", systemImage: "stop.fill") {
                        desk.press(.init(action: .stop, thread: desk.current))
                    }
                    .accessibilityIdentifier("stop")
                } else if desk.running && address.ask == nil {
                    Button("Steer", systemImage: "arrow.turn.up.right") {
                        desk.send(steer: true)
                        focused = false
                    }
                    .buttonStyle(.glassProminent)
                    .tint(.white)
                    .foregroundStyle(.black)
                    .disabled(!desk.uploading.isEmpty)
                    .accessibilityIdentifier("steer")
                } else {
                    let empty = desk.text.isEmpty && (address.ask != nil || desk.attachments.isEmpty)
                    Button {
                        address.send(on: desk)
                        focused = false
                    } label: {
                        Label(address.ask == nil ? "Send" : "Answer", systemImage: "arrow.up")
                            .foregroundStyle(empty ? Color.white : Color.black).fontWeight(.bold)
                    }
                    .buttonStyle(.glassProminent)
                    .tint(empty ? Color.gray : Color.white)
                    .disabled(empty || !desk.uploading.isEmpty)
                    .accessibilityIdentifier("send")
                }
            }
            .labelStyle(.iconOnly)
            .buttonStyle(.glass)
            .buttonBorderShape(.circle)
            .controlSize(.large)
            .disabled(desk.locked)
        }
    }
}
