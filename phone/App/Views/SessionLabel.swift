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

    private var status: (String, Color, String) {
        switch session.state {
        case "asks": ("questionmark.circle.fill", Ink.ask, "Needs you")
        case "working": ("waveform", Ink.words, "Working")
        case "stopped": ("stop.circle", Ink.stopped, "Stopped")
        case "fresh": ("checkmark.circle.fill", Ink.working, "Done, unread")
        case "limit": ("hourglass", Ink.quiet, "At limit")
        case "waits": ("clock", Ink.quiet, "Waiting")
        default: ("moon", Ink.quiet, "Resting")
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
        if let stamp = session.then, stamp > 0 {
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
        return VStack(alignment: .leading, spacing: 6) {
            layout {
                Text(session.name)
                    .font(.headline)
                    .lineLimit(size.isAccessibilitySize ? nil : 1)
                    .frame(maxWidth: .infinity, alignment: .leading)
                if let time {
                    Text(time).font(.footnote).foregroundStyle(Ink.quiet)
                        .monospacedDigit().layoutPriority(1)
                }
            }
            layout {
                HStack(alignment: .firstTextBaseline, spacing: 7) {
                    Image(systemName: status.0)
                        .foregroundStyle(status.1)
                        .frame(minWidth: 16)
                    summary
                        .lineLimit(size.isAccessibilitySize ? nil : 1)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                if let computer = session.computer {
                    HStack(spacing: 4) {
                        if session.reach == "Away" { Image(systemName: "wifi.slash") }
                        if session.reach == "Connecting" { Image(systemName: "clock") }
                        Text(computer).lineLimit(size.isAccessibilitySize ? nil : 1)
                    }
                    .font(.footnote).foregroundStyle(Ink.quiet)
                    .frame(maxWidth: size.isAccessibilitySize ? nil : 106, alignment: .trailing)
                    .fixedSize(horizontal: !size.isAccessibilitySize, vertical: false)
                    .layoutPriority(1)
                }
            }
        }
        .font(.subheadline)
        .foregroundStyle(Ink.words)
        .padding(.vertical, 8)
        .contentShape(Rectangle())
        .accessibilityElement(children: .ignore)
        .accessibilityLabel([session.name, status.2, detail, session.computer,
                             session.reach == "Away" ? "Offline" : nil,
                             session.reach == "Connecting" ? "Connecting" : nil, time]
            .compactMap { $0 }.joined(separator: ", "))
    }

    @ViewBuilder
    private var summary: some View {
        if let detail, !detail.isEmpty {
            if size.isAccessibilitySize {
                Text(status.2 + ". " + detail)
            } else {
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: 8) {
                        Text(status.2).foregroundStyle(Ink.quiet)
                        Text(detail).foregroundStyle(Ink.answer)
                    }
                    .fixedSize(horizontal: true, vertical: false)
                    Text(detail).foregroundStyle(Ink.answer)
                }
            }
        } else {
            Text(status.2).foregroundStyle(Ink.quiet)
        }
    }
}

struct StatusRows: View {
    let desk: PhoneDesk

    var body: some View {
        if !desk.computers.isEmpty {
            Section("Computers") {
                ForEach(desk.computers) { computer in
                    LabeledContent {
                        Text(computer.reach == "Here" ? "Connected" : computer.reach)
                    } label: {
                        Label(computer.name, systemImage: "desktopcomputer")
                    }
                    .listRowBackground(Color.clear)
                    .listRowSeparator(.hidden)
                }
            }
            .listSectionSeparator(.hidden)
        }
        if !desk.limits.isEmpty {
            Section("Plan limits") {
                ForEach(Array(desk.limits.enumerated()), id: \.offset) { _, limit in
                    ProgressView(value: Double(limit.percent), total: 100) {
                        Text([limit.provider, limit.computer, limit.name].compactMap { $0 }.joined(separator: " "))
                    } currentValueLabel: {
                        Text("\(limit.percent)%  \(limit.until)")
                    }
                    .tint(Ink.quiet)
                    .listRowBackground(Color.clear)
                    .listRowSeparator(.hidden)
                }
            }
            .listSectionSeparator(.hidden)
        }
    }
}
