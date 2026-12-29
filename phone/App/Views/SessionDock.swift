import SwiftUI

/// Keep the compose action separate from navigation, so one tap always starts
/// work and Back returns to the section the person was reading.
struct SessionDock: View {
    let desk: PhoneDesk
    let minimized: Bool
    @Namespace private var selection
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.accessibilityReduceTransparency) private var solid
    @Environment(\.dynamicTypeSize) private var type

    private var compact: Bool { minimized || type.isAccessibilitySize }
    private var motion: Animation? { reduceMotion ? nil : .snappy(duration: 0.26) }

    var body: some View {
        GlassEffectContainer(spacing: 8) {
            HStack(spacing: 14) {
                HStack(spacing: 0) {
                    item(.chats, "Chats", "bubble.left.and.bubble.right", id: "chats")
                    item(.inbox, "Inbox", "tray", id: "inbox")
                    item(.usage, "Usage", "chart.bar", id: "usage")
                }
                .padding(5)
                .background(solid ? Ink.raised : .clear, in: .capsule)
                .glassEffect(solid ? .identity : .regular, in: .capsule)
                if compact { Spacer(minLength: 0) }
                Button {
                    desk.press(.init(action: .new))
                } label: {
                    Label("New chat", systemImage: "square.and.pencil")
                        .labelStyle(.iconOnly)
                        .font(.title3.weight(.medium))
                        .frame(width: 56, height: 56)
                        .contentShape(.circle)
                }
                .buttonStyle(.plain)
                .background(solid ? Ink.raised : .clear, in: .circle)
                .glassEffect(solid ? .identity : .regular.interactive(), in: .circle)
                .accessibilityIdentifier("newSession")
                .accessibilityShowsLargeContentViewer()
                .disabled(desk.locked)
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
            VStack(spacing: 2) {
                Image(systemName: symbol)
                    .symbolVariant(selected ? .fill : .none)
                    .font(.system(size: 19, weight: .medium))
                    .frame(height: 23)
                if !compact {
                    Text(name).font(.caption2.weight(.semibold)).lineLimit(1)
                        .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
                }
            }
            .foregroundStyle(selected ? Ink.words : Ink.quiet)
            .frame(minWidth: 44, maxWidth: compact ? 52 : .infinity, minHeight: compact ? 44 : 50)
            .background {
                if selected {
                    Capsule().fill(solid ? Color(white: 0.30) : Color.white.opacity(0.14))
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
            Label(name, systemImage: symbol)
        }
    }
}
