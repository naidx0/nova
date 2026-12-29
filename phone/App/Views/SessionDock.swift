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
                    item(.chats, "Chats", "bubble.left", id: "chats")
                    item(.inbox, "Inbox", "tray", id: "inbox")
                    item(.usage, "Usage", "chart.bar", id: "usage")
                    item(.settings, "Settings", "gearshape", id: "settings")
                }
                .padding(compact ? 3 : 5)
                .background(solid ? Ink.raised : .clear, in: .capsule)
                .glassEffect(solid ? .identity : .regular, in: .capsule)
                if compact { Spacer(minLength: 0) }
                Button {
                    desk.press(.init(action: .new))
                } label: {
                    Label("New chat", systemImage: "square.and.pencil")
                        .labelStyle(.iconOnly)
                        .font(.title3.weight(.medium))
                        .frame(width: compact ? 50 : 56, height: compact ? 50 : 56)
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
        .padding(.horizontal, compact ? 16 : 22)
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
            Image(systemName: symbol)
                .symbolVariant(selected ? .fill : .none)
                .font(.system(size: compact ? 18 : 21, weight: .medium))
                .foregroundStyle(selected ? Color(uiColor: .systemBlue) : Ink.words)
                .frame(minWidth: 44, maxWidth: compact ? 44 : .infinity, minHeight: compact ? 44 : 46)
                .background {
                    if selected {
                        Capsule().fill(solid ? Ink.page : .black.opacity(0.42))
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
