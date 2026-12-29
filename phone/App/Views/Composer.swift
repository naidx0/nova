import SwiftUI

struct Composer: View {
    let desk: PhoneDesk
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @FocusState private var focused: Bool
    @State private var choosing = false
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        GlassEffectContainer(spacing: 4) {
            VStack(alignment: .leading, spacing: 8) {
                if let session = desk.session, session.state == "working",
                   session.reach == "Here", !desk.saved, !(size.isAccessibilitySize && focused) {
                    Label {
                        Text(verbatim: session.activityStep)
                            .lineLimit(size.isAccessibilitySize ? 2 : 1)
                    } icon: {
                        Image(systemName: "waveform")
                            .accessibilityHidden(true)
                    }
                    .font(.footnote.weight(.medium))
                    .foregroundStyle(Ink.words)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 8)
                    .modifier(FloatingSurface(shape: Capsule()))
                    .accessibilityIdentifier("talk.step")
                }
                input.fixedSize(horizontal: false, vertical: true)
            }
        }
        .padding(.horizontal, 12)
        .padding(.bottom, 8)
        .sensoryFeedback(.impact(weight: .light), trigger: desk.sentFeedback)
    }

    private var input: some View {
        let address = ComposerTarget(desk)
        return VStack(alignment: .leading, spacing: 0) {
            if !desk.attachments.isEmpty || desk.transferring {
                ScrollView(.horizontal) {
                    HStack {
                        if desk.preparation.busy {
                            HStack(spacing: 8) {
                                ProgressView().controlSize(.small)
                                Text("Preparing attachment").font(.footnote)
                                Button {
                                    desk.preparation.cancel()
                                } label: {
                                    Label("Cancel attachment", systemImage: "xmark.circle.fill")
                                        .labelStyle(.iconOnly)
                                        .frame(minWidth: 44, minHeight: 44)
                                        .contentShape(Rectangle())
                                }
                                .accessibilityIdentifier("attach.cancel")
                            }
                            .padding(.leading, 12)
                        }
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
                if address.ask != nil && !desk.attachments.isEmpty {
                    Text("Remove attachments to answer.")
                        .font(.footnote)
                        .foregroundStyle(Ink.quiet)
                        .padding(.horizontal, 12)
                }
            }
            if address.ask != nil && !desk.text.isEmpty {
                Label(address.prompt.map { "Your answer to “\($0)”" } ?? "Your answer", systemImage: "arrowshape.turn.up.left.fill")
                    .font(.footnote).foregroundStyle(Ink.ask).lineLimit(2)
                    .padding(.horizontal, 12)
            }
            field(address)
            HStack(spacing: 6) {
                PhotoButton(desk: desk)
                    .font(.title3)
                    .background(Ink.words.opacity(0.09), in: .circle)
                    .layoutPriority(1)
                NewWork(desk: desk, choosing: $choosing)
                Spacer(minLength: 0)
                action(address)
                    .layoutPriority(1)
            }
        }
        .padding(6)
        .modifier(FloatingSurface(shape: RoundedRectangle(cornerRadius: Ink.boxRadius + 6, style: .continuous)))
    }

    private func field(_ address: ComposerTarget) -> some View {
        let placeholder = desk.places == nil ? "Message" : (size.isAccessibilitySize ? "Task" : "Describe the task")
        let hint = size.isAccessibilitySize && address.ask != nil ? "Reply" : address.placeholder ?? placeholder
        return TextField(hint, text: Binding(get: { desk.text }, set: { value in
            desk.edit(value, at: address)
        }), prompt: Text(hint).foregroundColor(Ink.quiet), axis: .vertical)
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
            .lineLimit(1...(size.isAccessibilitySize ? 2 : 6))
            .frame(maxHeight: size.isAccessibilitySize ? 145 : 185, alignment: .bottom)
            .fixedSize(horizontal: false, vertical: true)
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
            .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
            .focused($focused)
            .accessibilityIdentifier("message")
    }

    private func action(_ address: ComposerTarget) -> some View {
        HStack(spacing: 4) {
            if desk.running && desk.text.isEmpty && desk.attachments.isEmpty {
                Button {
                    desk.press(.init(action: .stop, thread: desk.current))
                } label: {
                    NovaGlyph("stop", size: 19)
                }
                .accessibilityLabel("Stop")
                .accessibilityIdentifier("stop")
            } else if desk.running && address.ask == nil {
                Button("Steer", systemImage: "arrow.turn.up.right") {
                    guard !desk.transferring else { return }
                    desk.send(steer: true)
                    focused = false
                }
                .buttonStyle(.glassProminent)
                .tint(.white)
                .foregroundStyle(.black)
                .disabled(desk.transferring)
                .accessibilityIdentifier("steer")
            } else {
                let blocked = desk.transferring || (address.ask != nil && !desk.attachments.isEmpty)
                let empty = desk.text.isEmpty && (address.ask != nil || desk.attachments.isEmpty)
                Button {
                    guard !blocked else { return }
                    address.send(on: desk)
                    focused = false
                } label: {
                    Label(address.ask == nil ? "Send" : "Answer", systemImage: "arrow.up")
                        .foregroundStyle(empty ? Color.white : Color.black).fontWeight(.bold)
                }
                .buttonStyle(.glassProminent)
                .tint(empty ? Color.gray : Color.white)
                .opacity(empty ? 0.42 : 1)
                .disabled(empty || blocked)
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
