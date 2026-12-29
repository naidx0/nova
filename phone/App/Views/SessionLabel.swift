import SwiftUI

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

    var body: some View {
        let layout = size.isAccessibilitySize ? AnyLayout(VStackLayout(alignment: .leading)) :
            AnyLayout(HStackLayout(alignment: .firstTextBaseline))
        VStack(alignment: .leading, spacing: 5) {
            layout {
                Text(session.name).font(.headline).frame(maxWidth: .infinity, alignment: .leading)
                if let time = session.then, time > 0 {
                    Text(Date(timeIntervalSince1970: Double(time) / 1000), format: .dateTime.hour().minute())
                        .font(.footnote).foregroundStyle(Ink.quiet)
                }
            }
            Label(status.2, systemImage: status.0).foregroundStyle(status.1)
            if let line = session.line, !line.isEmpty, line != session.project {
                Text(line).lineLimit(size.isAccessibilitySize ? nil : 2).foregroundStyle(Ink.quiet)
            }
            layout {
                if let computer = session.computer {
                    Label(computer, systemImage: "desktopcomputer")
                }
                if let project = session.project, !project.isEmpty {
                    Label(project, systemImage: "folder")
                }
                if session.reach == "Away" { Text("Offline") }
            }
            .font(.footnote).foregroundStyle(Ink.quiet)
        }
        .font(.subheadline)
        .foregroundStyle(Ink.words)
        .padding(.vertical, 6)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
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
                }
            }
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
                }
            }
        }
    }
}
