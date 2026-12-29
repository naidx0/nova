import SwiftUI

/// A subtle lift keeps the system material visible even against Black.
/// Use opaque Nova surfaces when the system asks for extra contrast.
struct FloatingSurface<S: Shape>: ViewModifier {
    let shape: S
    var interactive = false
    @AppStorage("ultraDark") private var ultra = true
    @Environment(\.accessibilityReduceTransparency) private var reduceTransparency
    @Environment(\.colorSchemeContrast) private var contrast

    func body(content: Content) -> some View {
        let solid = reduceTransparency || contrast == .increased
        let glass: Glass = interactive ? .regular.interactive() : .regular
        content
            .background(solid ? (ultra ? Ink.blackChosen : Ink.raised) : Ink.words.opacity(0.055), in: shape)
            .glassEffect(solid ? .identity : glass, in: shape)
            .overlay {
                if contrast == .increased {
                    shape.stroke(Ink.navName, lineWidth: 1.5).allowsHitTesting(false)
                }
            }
    }
}

/// Back from a new chat returns to the section the person was reading.
struct SessionDock: View {
    let desk: PhoneDesk
    let minimized: Bool
    @Namespace private var selection
    @Environment(\.accessibilityDifferentiateWithoutColor) private var differentiate
    @Environment(\.colorSchemeContrast) private var contrast
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.dynamicTypeSize) private var type

    private var compact: Bool { minimized || type.isAccessibilitySize }
    private var motion: Animation? { reduceMotion ? nil : .snappy(duration: 0.26) }

    var body: some View {
        GlassEffectContainer(spacing: 8) {
            HStack(spacing: 0) {
                Button {
                    desk.press(.init(action: .new))
                } label: {
                    HStack(spacing: 7) {
                        NovaGlyph("chat-new", size: 22)
                        if !compact && type <= .xLarge {
                            Text("New").font(.body.weight(.semibold))
                        }
                    }
                    .padding(.horizontal, compact ? 0 : 16)
                    .frame(minWidth: 50, minHeight: compact ? 50 : 56)
                    .contentShape(.capsule)
                }
                .buttonStyle(.plain)
                .modifier(FloatingSurface(shape: Capsule(), interactive: true))
                .accessibilityLabel("New chat")
                .accessibilityIdentifier("newSession")
                .accessibilityShowsLargeContentViewer {
                    Label("New chat", image: "nova-chat-new")
                }
                .disabled(desk.locked)
                Spacer(minLength: 12)
                HStack(spacing: 0) {
                    item(.chats, "Chats", "chat", id: "chats")
                    item(.inbox, "Inbox", "inbox", id: "inbox")
                    item(.usage, "Usage", "usage", id: "usage")
                    item(.settings, "Settings", "settings", id: "settings")
                }
                .padding(compact ? 3 : 5)
                .modifier(FloatingSurface(shape: Capsule()))
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 8)
        .animation(motion, value: compact)
        .animation(motion, value: desk.section)
        .sensoryFeedback(.selection, trigger: desk.section)
    }

    private func item(_ section: PhoneDesk.Destination, _ name: String, _ symbol: String, id: String) -> some View {
        let selected = desk.section == section
        return Button {
            desk.section = section
        } label: {
            NovaGlyph(symbol, size: compact ? 20 : 23)
                .foregroundStyle(selected ? Ink.words : Ink.navName)
                .frame(minWidth: 44, maxWidth: compact ? 44 : 56, minHeight: compact ? 44 : 46)
                .background {
                    if selected {
                        Capsule().fill(Ink.words.opacity(0.16))
                            .overlay {
                                if differentiate || contrast == .increased {
                                    Capsule().strokeBorder(Ink.words, lineWidth: 2)
                                }
                            }
                            .matchedGeometryEffect(id: "current", in: selection)
                    }
                }
                .contentShape(.capsule)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(name)
        .accessibilityIdentifier(id)
        .accessibilityAddTraits(selected ? .isSelected : [])
        .accessibilityShowsLargeContentViewer {
            Label(name, image: "nova-" + symbol)
        }
    }
}
