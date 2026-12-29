import SwiftUI

/// Chats and Inbox use one card, with separate routes for opening and answering.
struct QuestionCard: ViewModifier {
    @AppStorage("ultraDark") private var ultra = false

    func body(content: Content) -> some View {
        content
            .padding(.horizontal, 16)
            .padding(.top, 6)
            .padding(.bottom, 16)
            .background(ultra ? Ink.night : Ink.raised, in: .rect(cornerRadius: 20))
            .padding(.vertical, 6)
    }
}

struct QuestionHeader: View {
    let name: String
    let computer: String?
    var arrived: Date?
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        let layout = size.isAccessibilitySize ? AnyLayout(VStackLayout(alignment: .leading)) :
            AnyLayout(HStackLayout(alignment: .firstTextBaseline))
        layout {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Image(systemName: "questionmark.circle.fill")
                    .foregroundStyle(Ink.ask)
                Text(name).foregroundStyle(Ink.words)
            }
            .font(.headline)
            .frame(maxWidth: .infinity, alignment: .leading)
            if let computer {
                Text(computer).font(.footnote).foregroundStyle(Ink.quiet)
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
        .accessibilityLabel([name, computer, arrived?.formatted(date: .abbreviated, time: .shortened)]
            .compactMap { $0 }.joined(separator: ", "))
    }
}
