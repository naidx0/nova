import SwiftUI

/// Both destination menus use the addresses shown in this projection, including
/// when two computers have projects with identical display names.
struct WorkDestination: View {
    let desk: PhoneDesk
    let places: WorkPlaces
    let thread: String

    var body: some View {
        Menu {
            if !places.projects.isEmpty {
                Section("Project") { projects }
            }
            Section("Computer") { computers }
        } label: {
            NovaGlyph("folder", size: 23)
        }
        .accessibilityLabel("Project and computer")
        .accessibilityValue([places.computer, places.project].compactMap { $0 }.joined(separator: ", "))
        .accessibilityIdentifier("work.destination")
        .disabled(desk.destinationLocked)
    }

    fileprivate var projects: some View {
        ForEach(places.projects) { project in
            Button {
                desk.press(project.select(thread: thread))
            } label: {
                Label {
                    Text(verbatim: project.name)
                    Text(verbatim: [project.computer, project.folder].compactMap { $0 }.joined(separator: ", "))
                } icon: {
                    DeviceSign(name: project.deviceSign, row: true)
                }
            }
            .accessibilityIdentifier("work.project")
        }
    }

    fileprivate var computers: some View {
        ForEach(places.computers, id: \.n) { computer in
            Button {
                desk.press(computer.select(thread: thread))
            } label: {
                Label {
                    Text(verbatim: computer.name)
                    Text(verbatim: computer.words)
                } icon: {
                    DeviceSign(name: desk.computers.first { $0.n == computer.n }?.deviceSign, row: true)
                }
            }
            .accessibilityIdentifier("work.computer")
        }
    }
}

struct NewChatPrompt: View {
    let desk: PhoneDesk
    let places: WorkPlaces
    let thread: String

    @Environment(\.dynamicTypeSize) private var type
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        VStack(spacing: 8) {
            if !type.isAccessibilitySize {
                NovaFace(lookingUp: desk.locked)
                    .frame(width: 52, height: 52)
                    .padding(.bottom, 6)
            }
            if !type.isAccessibilitySize || desk.text.isEmpty {
                Text("What’s next?")
                    .font(.title.bold())
                    .accessibilityAddTraits(.isHeader)
                    .accessibilityIdentifier("work.prompt")
            }
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 14) { choices }
                    .fixedSize(horizontal: true, vertical: false)
                VStack(spacing: 4) { choices }
            }
        }
        .multilineTextAlignment(.center)
        .buttonStyle(.plain)
        .tint(Ink.words)
        .disabled(desk.destinationLocked)
        .sensoryFeedback(.selection, trigger: [places.project, places.computer ?? ""])
        .animation(reduceMotion ? nil : .smooth(duration: 0.2), value: places.project)
        .frame(maxWidth: .infinity)
        .padding(type.isAccessibilitySize && !desk.text.isEmpty ? 8 : 24)
    }

    @ViewBuilder private var choices: some View {
        let destination = WorkDestination(desk: desk, places: places, thread: thread)
        if !places.projects.isEmpty {
            Menu {
                destination.projects
            } label: {
                HStack(spacing: 6) {
                    NovaGlyph("folder", size: 19)
                    Text(verbatim: places.project).fixedSize(horizontal: false, vertical: true)
                    Image(systemName: "chevron.down").font(.caption.weight(.semibold))
                }
                .font(.body.weight(.medium))
                .frame(minWidth: 44, minHeight: 44)
                .contentShape(Rectangle())
            }
            .accessibilityLabel("Project")
            .accessibilityValue(places.project)
            .accessibilityIdentifier("work.prompt.project")
        }
        if let computer = places.computer {
            Menu {
                destination.computers
            } label: {
                HStack(spacing: 6) {
                    DeviceSign(name: places.deviceSign)
                    Text(verbatim: computer).fixedSize(horizontal: false, vertical: true)
                    if !places.computers.isEmpty {
                        Image(systemName: "chevron.down").font(.caption.weight(.semibold))
                    }
                }
                .font(.body)
                .foregroundStyle(Ink.quiet)
                .frame(minWidth: 44, minHeight: 44)
                .contentShape(Rectangle())
            }
            .accessibilityLabel("Computer")
            .accessibilityValue(computer)
            .accessibilityIdentifier("work.prompt.computer")
            .disabled(places.computers.isEmpty)
        }
    }
}

/// The draft and selected model come from the same Rust projection.
struct NewWork: View {
    let desk: PhoneDesk
    @Binding var choosing: Bool

    var body: some View {
        if let thread = desk.current, desk.asksWho || desk.model != nil || choosing {
            let model = (desk.model?.first).flatMap { $0.isEmpty ? nil : $0 } ?? "Choose model"
            Button {
                showModels(thread)
            } label: {
                ViewThatFits(in: .horizontal) {
                    modelLabel(model, showEffort: true)
                    modelLabel(model, showEffort: false)
                    Image(systemName: "cpu")
                        .font(.body.weight(.medium))
                }
                .frame(minWidth: 44, minHeight: 44, alignment: .leading)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Agent and model")
            .accessibilityValue((desk.model ?? []).filter { !$0.isEmpty }.joined(separator: ", "))
            .accessibilityIdentifier("work.model")
            .accessibilityShowsLargeContentViewer {
                Text(verbatim: (desk.model ?? [model]).joined(separator: ", "))
            }
            .disabled(desk.modelLocked)
            .onChange(of: desk.asksWho, initial: true) { _, asks in
                if asks && !choosing { showModels(thread) }
            }
            .sheet(isPresented: $choosing) {
                ModelSheet(desk: desk, thread: thread)
                    .presentationDetents([.medium, .large])
                    .modifier(NovaSheetGlass())
            }
        }
    }

    private func modelLabel(_ model: String, showEffort: Bool) -> some View {
        HStack(spacing: 6) {
            AgentMark(agent: desk.session?.agent)
            Text(verbatim: model).foregroundStyle(Ink.words)
            if showEffort, let effort = desk.model?.dropFirst().first, !effort.isEmpty {
                Text(verbatim: effort)
            }
            Image(systemName: "chevron.down").imageScale(.small)
        }
        .font(.footnote.weight(.medium))
        .foregroundStyle(Ink.quiet)
        .fixedSize()
    }

    private func showModels(_ thread: String) {
        choosing = desk.press(.init(action: .models, thread: thread))
    }
}

private struct ModelSheet: View {
    let desk: PhoneDesk
    let thread: String
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            List {
                if let choices = desk.choosing {
                    if let asks = choices.asks { Text(asks) }
                    if !choices.efforts.isEmpty {
                        Picker("Effort", selection: Binding(
                            get: { choices.effort },
                            set: { step in desk.press(.init(action: .effort, thread: thread, step: step)) }
                        )) {
                            ForEach(choices.efforts.indices, id: \.self) { index in
                                Text(choices.efforts[index]).tag(index)
                            }
                        }
                    }
                    ForEach(choices.rows.indices, id: \.self) { index in
                        modelRow(choices.rows[index])
                    }
                    if choices.rows.isEmpty {
                        Text("No models available").foregroundStyle(Ink.quiet)
                    }
                } else if desk.locked {
                    ProgressView()
                } else {
                    Text("No models available").foregroundStyle(Ink.quiet)
                }
            }
            .disabled(desk.modelLocked)
            .navigationTitle("Agent and model")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { Button("Done") { dismiss() } }
            .onChange(of: desk.asksWho) { was, asks in
                if was && !asks { dismiss() }
            }
        }
        .tint(Ink.words)
    }

    @ViewBuilder
    private func modelRow(_ row: ModelChoices.Row) -> some View {
        if let head = row.head {
            Text(head)
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(Ink.quiet)
                .accessibilityAddTraits(.isHeader)
                .listRowBackground(Color.clear)
        } else if let command = row.select(thread: thread) {
            Button {
                desk.press(command)
            } label: {
                HStack {
                    if let title = row.title {
                        Text(title)
                        Spacer()
                        if row.on == true { Image(systemName: "checkmark").accessibilityHidden(true) }
                    } else if let more = row.more {
                        Text(more)
                        Spacer()
                        Image(systemName: row.open == true ? "chevron.down" : "chevron.right")
                            .accessibilityHidden(true)
                    }
                }
                .frame(minHeight: 44)
                .contentShape(Rectangle())
            }
            .accessibilityAddTraits(row.on == true ? .isSelected : [])
        }
    }
}
