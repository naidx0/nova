import SwiftUI

struct Composer: View {
    let desk: PhoneDesk
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @FocusState private var focused: Bool
    @State private var composing: ComposerTarget?
    @State private var choosing = false
    @Environment(\.dynamicTypeSize) private var size
    @Environment(\.accessibilityReduceTransparency) private var solid

    var body: some View {
        GlassEffectContainer(spacing: 4) {
            VStack(alignment: .leading, spacing: 8) {
                if let session = desk.session, session.state == "working",
                   session.reach == "Here", !desk.saved {
                    Label {
                        Text(verbatim: session.activityStep)
                            .lineLimit(1)
                    } icon: {
                        Image(systemName: "waveform")
                            .symbolEffect(.variableColor.iterative, options: .repeating, isActive: !reduceMotion)
                            .accessibilityHidden(true)
                    }
                    .font(.footnote.weight(.medium))
                    .foregroundStyle(Ink.words)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 8)
                    .background(solid ? Ink.raised : .clear, in: .capsule)
                    .glassEffect(solid ? .identity : .regular, in: .capsule)
                    .accessibilityIdentifier("talk.step")
                }
                HStack(alignment: .bottom, spacing: 8) {
                    if !size.isAccessibilitySize {
                        PhotoButton(desk: desk)
                            .frame(width: 50, height: 50)
                            .background(solid ? Ink.raised : .clear, in: .circle)
                            .glassEffect(solid ? .identity : .regular.interactive(), in: .circle)
                            .padding(.bottom, 5)
                    }
                    input
                }
            }
        }
        .padding(.horizontal, 12)
        .padding(.bottom, 8)
        .sensoryFeedback(.impact(weight: .light), trigger: desk.sentFeedback)
    }

    private var input: some View {
        let address = composing ?? ComposerTarget(desk)
        return VStack(alignment: .leading, spacing: 6) {
            if !desk.attachments.isEmpty || !desk.uploading.isEmpty {
                ScrollView(.horizontal) {
                    HStack {
                        ForEach(Array(desk.attachments.enumerated()), id: \.offset) { index, name in
                            Button {
                                desk.press(.init(action: .detach, thread: desk.current, name: name, n: index))
                            } label: {
                                Label(name, systemImage: "xmark.circle.fill").lineLimit(1)
                            }
                            .buttonStyle(.bordered)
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
            if let prompt = address.prompt, focused && !desk.text.isEmpty {
                Label(prompt, systemImage: "arrowshape.turn.up.left.fill")
                    .font(.footnote).foregroundStyle(Ink.ask).lineLimit(2)
                    .padding(.horizontal, 12)
            }
            Group {
                if size.isAccessibilitySize {
                    VStack(spacing: 6) {
                        field(address)
                        HStack(spacing: 8) {
                            PhotoButton(desk: desk)
                            if focused || desk.asksWho || choosing {
                                NewWork(desk: desk, choosing: $choosing)
                            }
                            Spacer(minLength: 0)
                            action(address)
                        }
                    }
                } else {
                    HStack(alignment: .bottom, spacing: 4) {
                        field(address)
                        action(address)
                    }
                }
            }
            if !size.isAccessibilitySize && (focused || desk.asksWho || choosing) {
                NewWork(desk: desk, choosing: $choosing)
            }
        }
        .onChange(of: desk.places != nil, initial: true) { _, fresh in
            if fresh { focused = true }
        }
        .onChange(of: desk.text.isEmpty) { _, empty in
            if empty { composing = nil }
        }
        .padding(6)
        .background(solid ? Ink.raised : .clear, in: .rect(cornerRadius: 30))
        .glassEffect(solid ? .identity : .regular, in: .rect(cornerRadius: 30))
    }

    private func field(_ address: ComposerTarget) -> some View {
        let hint = size.isAccessibilitySize && address.ask != nil ? "Reply" : address.placeholder ?? "Message"
        return TextField(hint, text: Binding(get: { desk.text }, set: { value in
            if !desk.locked && desk.text.isEmpty && !value.isEmpty { composing = address }
            desk.edit(value)
        }), prompt: Text(hint).foregroundColor(Ink.quiet), axis: .vertical)
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
            .lineLimit(1...6)
            .frame(maxHeight: size.isAccessibilitySize ? 145 : 185, alignment: .bottom)
            .fixedSize(horizontal: false, vertical: true)
            .padding(.horizontal, 16)
            .padding(.vertical, 10)
            .frame(minHeight: 48)
            .focused($focused)
            .accessibilityIdentifier("message")
    }

    private func action(_ address: ComposerTarget) -> some View {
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
                .opacity(empty ? 0.42 : 1)
                .disabled(empty || !desk.uploading.isEmpty)
                .accessibilityIdentifier("send")
            }
        }
        .animation(reduceMotion ? .easeOut(duration: 0.14) : .smooth(duration: 0.22), value: desk.running)
        .animation(reduceMotion ? .easeOut(duration: 0.14) : .smooth(duration: 0.22), value: desk.text.isEmpty)
        .labelStyle(.iconOnly)
        .buttonStyle(.glass)
        .buttonBorderShape(.circle)
        .controlSize(.large)
        .disabled(desk.locked)
    }
}
