import SwiftUI

/// Chats and Inbox use one card, with separate routes for opening and answering.
struct QuestionCard: ViewModifier {
    @AppStorage("ultraDark") private var ultra = true

    func body(content: Content) -> some View {
        content
            .padding(.horizontal, 16)
            .padding(.top, 6)
            .padding(.bottom, 16)
            .background(ultra ? Ink.blackRaised : Ink.raised, in: .rect(cornerRadius: Ink.paneRadius))
            .padding(.vertical, 6)
    }
}

struct QuestionHeader: View {
    let name: String
    let computer, deviceSign: String?
    let connection: String?
    var arrived: Date?
    var sign = "asks"
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        let layout = size.isAccessibilitySize ? AnyLayout(VStackLayout(alignment: .leading)) :
            AnyLayout(HStackLayout(alignment: .firstTextBaseline))
        layout {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                switch sign {
                case "stopped": NovaGlyph("cell-error", size: 20).foregroundStyle(Ink.stopped)
                case "limit": Image(systemName: "hourglass").foregroundStyle(Ink.quiet)
                case "fresh": NovaGlyph("cell-done", size: 20).foregroundStyle(Ink.quiet)
                default: NovaGlyph("cell-asks", size: 20).foregroundStyle(Ink.ask)
                }
                Text(name).foregroundStyle(Ink.words)
            }
            .font(.headline)
            .frame(maxWidth: .infinity, alignment: .leading)
            if computer != nil || connection != nil {
                VStack(alignment: size.isAccessibilitySize ? .leading : .trailing, spacing: 2) {
                    if let computer {
                        HStack(spacing: 4) {
                            DeviceSign(name: deviceSign)
                            Text(computer)
                        }
                    }
                    if let connection { Text(connection).fontWeight(.medium) }
                }
                .font(.footnote)
                .foregroundStyle(Ink.quiet)
            }
            if let arrived {
                TimelineView(.everyMinute) { tick in
                    Text(SessionTime.label(for: arrived, now: tick.date))
                        .font(.footnote).monospacedDigit().foregroundStyle(Ink.quiet)
                }
                .layoutPriority(1)
            }
        }
        .frame(minHeight: 44)
        .contentShape(Rectangle())
        .accessibilityElement(children: .ignore)
        .accessibilityLabel([name, computer, connection, arrived?.formatted(date: .abbreviated, time: .shortened)]
            .compactMap { $0 }.joined(separator: ", "))
    }
}

struct QuestionChoice: View {
    let number: Int
    let title: String
    let note: String?
    let selected: Bool?

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            Text(number, format: .number)
                .font(.body.monospacedDigit().weight(.medium))
                .foregroundStyle(Ink.quiet)
            VStack(alignment: .leading, spacing: 3) {
                Text(title)
                if let note, !note.isEmpty {
                    Text(note).font(.footnote).foregroundStyle(Ink.quiet)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            if let selected {
                Image(systemName: selected ? "checkmark.circle.fill" : "circle")
                    .accessibilityHidden(true)
            }
        }
        .lineLimit(nil)
        .fixedSize(horizontal: false, vertical: true)
        .multilineTextAlignment(.leading)
        .foregroundStyle(Ink.words)
        .padding(.horizontal, 14)
        .padding(.vertical, 8)
        .frame(minHeight: 48)
        .background(Color.white.opacity(0.09), in: .rect(cornerRadius: Ink.rowRadius))
        .overlay {
            if selected == true {
                RoundedRectangle(cornerRadius: Ink.rowRadius).strokeBorder(Ink.ask, lineWidth: 2)
            }
        }
        .contentShape(Rectangle())
    }
}
