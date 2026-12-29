import SwiftUI

/// Use the desk's plan order, names, percent used and reset text verbatim.
/// A computer appears in the heading only when the desk supplies one.
private struct UsagePlan: Identifiable {
    struct Heading: Hashable {
        let provider: String
        let computer: String?
        let deviceSign: String?
    }
    let id: Heading
    var limits: [PlanLimit]

    static func cards(_ limits: [PlanLimit]) -> [Self] {
        var result: [Self] = []
        for limit in limits {
            let heading = Heading(provider: limit.provider, computer: limit.computer, deviceSign: limit.deviceSign)
            if let index = result.firstIndex(where: { $0.id == heading }) {
                result[index].limits.append(limit)
            } else {
                result.append(Self(id: heading, limits: [limit]))
            }
        }
        return result
    }
}

struct UsageView: View {
    let desk: PhoneDesk
    @Binding var compact: Bool
    @Environment(\.dynamicTypeSize) private var size
    @AppStorage("ultraDark") private var ultra = true

    var body: some View {
        List {
            if desk.saved || desk.reach == "Away" {
                Label("Last known usage", systemImage: "wifi.slash")
                    .font(.subheadline)
                    .foregroundStyle(Ink.quiet)
                    .listRowBackground(Color.clear)
            }
            if desk.limits.isEmpty {
                Section {
                    let layout = size.isAccessibilitySize
                        ? AnyLayout(VStackLayout(alignment: .leading, spacing: 18))
                        : AnyLayout(HStackLayout(spacing: 18))
                    layout {
                        activity("Working", "waveform", desk.workingCount)
                        activity("Questions", "questionmark.circle", desk.waitingCount)
                    }
                    .padding(.vertical, 8)
                    .listRowBackground(surface)
                } footer: {
                    Text("No plan limits reported yet.")
                }
            } else {
                ForEach(UsagePlan.cards(desk.limits)) { plan in
                    Section {
                        VStack(alignment: .leading, spacing: 18) {
                            Label(plan.id.provider, systemImage: "gauge.with.dots.needle.67percent")
                                .font(.headline)
                                .accessibilityAddTraits(.isHeader)
                            if let computer = plan.id.computer {
                                Label { Text(computer) } icon: { DeviceSign(name: plan.id.deviceSign) }
                                    .font(.subheadline)
                                    .foregroundStyle(Ink.quiet)
                            }
                            ForEach(Array(plan.limits.enumerated()), id: \.offset) { _, limit in
                                meter(limit)
                            }
                        }
                        .padding(.vertical, 8)
                        .listRowBackground(surface)
                    }
                }
            }
            if !desk.computers.isEmpty {
                Section("Computers") {
                    ForEach(desk.computers) { computer in
                        ComputerStatus(computer: computer)
                    }
                }
                .listRowBackground(surface)
            }
        }
        .listStyle(.insetGrouped)
        .listSectionSpacing(16)
        .scrollContentBackground(.hidden)
        .background((ultra ? Ink.ultra : Ink.page).ignoresSafeArea())
        .modifier(ListTitle(title: "Usage", compact: $compact))
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Button("Refresh usage", systemImage: "arrow.clockwise") { refresh() }
                    .disabled(desk.locked)
            }
        }
        .refreshable { refresh() }
        .onAppear { refresh() }
    }

    private var surface: Color { ultra ? Ink.blackRaised : Ink.raised }

    private func refresh() {
        desk.press(.init(action: .refreshPlans))
    }

    private func activity(_ title: String, _ symbol: String, _ count: Int) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Label(title, systemImage: symbol).font(.subheadline).foregroundStyle(Ink.quiet)
            Text(count, format: .number)
                .font(.largeTitle.weight(.semibold))
                .monospacedDigit()
                .contentTransition(.numericText())
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .combine)
    }

    private func meter(_ limit: PlanLimit) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            LabeledContent(limit.name) {
                Text("\(limit.percent)% used").monospacedDigit().foregroundStyle(Ink.words)
            }
            ProgressView(value: Double(limit.percent), total: 100)
                .tint(limit.nearly == true ? Ink.words : Ink.words3)
                .accessibilityHidden(true)
            if !limit.until.isEmpty {
                Label(limit.until, systemImage: "arrow.clockwise")
                    .font(.footnote)
                    .foregroundStyle(Ink.quiet)
            }
        }
        .accessibilityElement(children: .combine)
    }
}

private struct ComputerStatus: View {
    let computer: Computer
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        let layout = size.isAccessibilitySize
            ? AnyLayout(VStackLayout(alignment: .leading, spacing: 6))
            : AnyLayout(HStackLayout(spacing: 12))
        layout {
            Label { Text(computer.name) } icon: { DeviceSign(name: computer.deviceSign, row: true) }
                .frame(maxWidth: .infinity, alignment: .leading)
            Text(computer.reach == "Here" ? "Connected" : computer.reach)
                .font(.subheadline)
                .foregroundStyle(Ink.quiet)
                .layoutPriority(1)
        }
        .frame(minHeight: 44)
    }
}

struct SettingsView: View {
    let desk: PhoneDesk
    @Binding var compact: Bool
    let pair: (PairMode) -> Void
    @Environment(\.dynamicTypeSize) private var size
    @AppStorage("liveDetails") private var liveDetails = false
    @AppStorage("ultraDark") private var ultra = true

    private var surface: Color { ultra ? Ink.blackRaised : Ink.raised }

    var body: some View {
        List {
            Section("Computers") {
                ForEach(desk.computers) { computer in
                    ComputerStatus(computer: computer)
                }
                Button {
                    pair(.scan)
                } label: {
                    Label { Text("Pair a computer") } icon: { DeviceSign(name: "phone", row: true) }
                        .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("pair.more")
                .disabled(desk.pairing)
            }
            .listRowSeparator(.hidden)
            .listRowBackground(surface)

            Section {
                Menu {
                    Picker("Appearance", selection: $ultra) {
                        Label("Night", systemImage: "moon").tag(false)
                        Label("Black", systemImage: "moon.fill").tag(true)
                    }
                } label: {
                    let layout = size.isAccessibilitySize ? AnyLayout(VStackLayout(alignment: .leading, spacing: 8)) :
                        AnyLayout(HStackLayout(spacing: 8))
                    layout {
                        Group {
                            if size.isAccessibilitySize {
                                Text("Appearance")
                            } else {
                                Label("Appearance", systemImage: "circle.lefthalf.filled")
                            }
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                        HStack(spacing: 8) {
                            if !size.isAccessibilitySize {
                                Image(systemName: ultra ? "moon.fill" : "moon")
                            }
                            Text(ultra ? "Black" : "Night")
                                .font(size.isAccessibilitySize ? .subheadline : .body)
                            Image(systemName: "chevron.up.chevron.down")
                                .font(.footnote)
                                .accessibilityHidden(true)
                        }
                        .foregroundStyle(Ink.quiet)
                    }
                    .lineLimit(nil)
                    .multilineTextAlignment(.leading)
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                    .contentShape(Rectangle())
                }
                .accessibilityLabel("Appearance")
                .accessibilityValue(ultra ? "Black" : "Night")
            }
            .listRowBackground(surface)

            Section {
                Toggle(isOn: $liveDetails) {
                    Label("Session details and approvals", systemImage: "lock.shield")
                        .fixedSize(horizontal: false, vertical: true)
                }
                .frame(minHeight: 44)
            } header: {
                Text("Live Activity")
            } footer: {
                Text("Shows names, steps and commands on the Lock Screen. Answers require authentication.")
            }
            .listRowBackground(surface)
        }
        .listStyle(.insetGrouped)
        .scrollContentBackground(.hidden)
        .background((ultra ? Ink.ultra : Ink.page).ignoresSafeArea())
        .modifier(ListTitle(title: "Settings", compact: $compact))
    }
}
