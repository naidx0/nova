import SwiftUI

enum SessionTime {
    static func label(for date: Date, now: Date, calendar: Calendar = .autoupdatingCurrent) -> String {
        let seconds = now.timeIntervalSince(date)
        if seconds < 60 { return "now" }
        if seconds < 3600 { return "\(Int(seconds / 60)) min" }
        if calendar.isDate(date, inSameDayAs: now) { return "\(Int(seconds / 3600)) hr" }
        if let week = calendar.date(byAdding: .day, value: -6, to: calendar.startOfDay(for: now)),
           date >= week {
            return date.formatted(.dateTime.weekday(.abbreviated))
        }
        return date.formatted(.dateTime.month(.abbreviated).day())
    }
}

struct SessionLabel: View {
    let session: Session
    @Environment(\.dynamicTypeSize) private var size

    private var status: (symbol: String, label: String) {
        switch session.state {
        case "asks": ("questionmark.circle.fill", "Needs you")
        case "working": ("waveform", "Working")
        case "stopped": ("stop.circle", "Stopped")
        case "fresh": ("checkmark.circle.fill", "Done, unread")
        case "limit": ("hourglass", "At limit")
        case "waits": ("clock", "Waiting")
        default: ("moon", "Resting")
        }
    }

    // Use the same vector marks as the desktop. A custom agent and the
    // isolated test engine have no maker artwork.
    @ViewBuilder private var mark: some View {
        if let agent = session.agent?.lowercased(), let color = ink(for: agent) {
            Image("agent-" + agent)
                .renderingMode(.template)
                .resizable()
                .scaledToFit()
                .foregroundStyle(color)
        } else {
            Image(systemName: "terminal")
                .font(.body.weight(.medium))
                .foregroundStyle(Ink.quiet)
        }
    }

    private func ink(for agent: String) -> Color? {
        switch agent {
        case "claude": Color(red: 0.96, green: 0.55, blue: 0.38)
        case "codex", "grok": Ink.words
        case "antigravity": .mint
        case "omp": .yellow
        case "devin": .purple
        default: nil
        }
    }

    private var detail: String? {
        for case let value? in [session.line, session.helpers, session.project]
            where !value.isEmpty && value != session.name && value != session.computer {
            return value
        }
        return nil
    }

    var body: some View {
        if let stamp = session.then, stamp > 0, session.reach != "Connecting" {
            let date = Date(timeIntervalSince1970: Double(stamp) / 1000)
            TimelineView(.everyMinute) { tick in
                row(time: SessionTime.label(for: date, now: tick.date))
            }
        } else {
            row(time: nil)
        }
    }

    private func row(time: String?) -> some View {
        let layout = size.isAccessibilitySize ? AnyLayout(VStackLayout(alignment: .leading, spacing: 3)) :
            AnyLayout(HStackLayout(alignment: .firstTextBaseline, spacing: 10))
        return HStack(alignment: .top, spacing: 10) {
            if !size.isAccessibilitySize {
                mark
                    .frame(width: 20, height: 22)
                    .accessibilityHidden(true)
            }
            VStack(alignment: .leading, spacing: 5) {
                layout {
                    Text(session.name)
                        .font(.body.weight(.medium))
                        .lineLimit(size.isAccessibilitySize ? nil : 1)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    if let time {
                        Text(time).font(.footnote).foregroundStyle(Ink.quiet)
                            .monospacedDigit().layoutPriority(1)
                    }
                }
                if let detail {
                    Text(detail)
                        .font(.subheadline).foregroundStyle(Ink.quiet)
                        .lineLimit(size.isAccessibilitySize ? nil : 1)
                }
                layout {
                    if let computer = session.computer {
                        HStack(spacing: 5) {
                            Image(systemName: reachIcon)
                            Text(computer).lineLimit(size.isAccessibilitySize ? nil : 1)
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                    }
                    HStack(spacing: 4) {
                        Image(systemName: status.symbol)
                        Text(status.label)
                    }
                    .foregroundStyle(session.state == "asks" ? Ink.ask : Ink.quiet)
                    .layoutPriority(1)
                }
                .font(.footnote)
                .foregroundStyle(Ink.quiet)
            }
        }
        .foregroundStyle(Ink.words)
        .padding(.vertical, 8)
        .contentShape(Rectangle())
        .accessibilityElement(children: .ignore)
        .accessibilityLabel([session.name, status.label, detail, session.computer, session.agent,
                             session.reach == "Away" ? "Offline" : nil,
                             session.reach == "Connecting" ? "Connecting" : nil, time]
            .compactMap { $0 }.joined(separator: ", "))
    }

    private var reachIcon: String {
        switch session.reach {
        case "Away": "wifi.slash"
        case "Connecting": "clock"
        default: session.laptop == true ? "laptopcomputer" : "desktopcomputer"
        }
    }
}
