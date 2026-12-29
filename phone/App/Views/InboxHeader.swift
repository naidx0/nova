import SwiftUI

/// The sender, subject and arrival stay in the same place when a letter opens.
struct InboxHeader: View {
    let row: InboxRow
    @Environment(\.dynamicTypeSize) private var size

    private var sender: String? {
        if row.service != nil, let who = row.who, !who.isEmpty { return who }
        return row.card?.from ?? row.notice?.who ?? row.who
    }

    var body: some View {
        let layout = size.isAccessibilitySize ? AnyLayout(VStackLayout(alignment: .leading, spacing: 3)) :
            AnyLayout(HStackLayout(alignment: .firstTextBaseline, spacing: 10))
        HStack(alignment: .top, spacing: 12) {
            if let service = row.service {
                ServiceMark(service: service)
                    .frame(width: 22, height: 22)
                    .accessibilityLabel(service.name)
            }
            VStack(alignment: .leading, spacing: 5) {
                layout {
                    if let sender, !sender.isEmpty {
                        Text(verbatim: sender)
                            .font(.subheadline.weight(.medium))
                            .frame(maxWidth: .infinity, alignment: .leading)
                    }
                    if let date = row.arrived {
                        TimelineView(.everyMinute) { tick in
                            Text(SessionTime.label(for: date, now: tick.date))
                                .font(.footnote).monospacedDigit()
                                .foregroundStyle(Ink.quiet)
                                .accessibilityLabel(date.formatted(date: .abbreviated, time: .shortened))
                        }
                        .layoutPriority(1)
                    }
                }
                Text(verbatim: row.heading).font(.body.weight(.medium))
                if let place = row.notice?.place, !place.isEmpty, place != row.service?.name {
                    Text(verbatim: place).font(.subheadline).foregroundStyle(Ink.quiet)
                }
                if row.card == nil, row.conversation?.isEmpty != false,
                   let more = row.notice?.more ?? row.about, !more.isEmpty {
                    Text(verbatim: more)
                        .font(row.notice?.runs == true ? .subheadline.monospaced() : .subheadline)
                        .lineLimit(size.isAccessibilitySize || row.notice != nil ? nil : 2)
                        .foregroundStyle(Ink.quiet)
                }
            }
        }
        .multilineTextAlignment(.leading)
        .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }
}

private struct ServiceMark: View {
    let service: InboxRow.Service

    private var ink: Color {
        switch service.key {
        case "linear": Color(red: 0.49, green: 0.53, blue: 0.91)
        case "sentry": Color(red: 0.60, green: 0.53, blue: 0.78)
        case "gmail": .red
        case "slack", "yahoo": .purple
        default: Ink.words
        }
    }

    private var mark: Image {
        switch service.key {
        case "mail": Image(systemName: "envelope")
        case "icloud": Image(systemName: "icloud.fill")
        case "yahoo": Image(systemName: "y.circle.fill")
        case "fastmail": Image(systemName: "f.circle.fill")
        case "meeting": Image(systemName: "mic")
        case "message": Image(systemName: "message")
        default:
            if let image = UIImage(named: "service-\(service.key)") {
                Image(uiImage: image).renderingMode(.template)
            } else {
                Image(systemName: "powerplug")
            }
        }
    }

    var body: some View {
        mark.resizable().scaledToFit().foregroundStyle(ink)
    }
}
