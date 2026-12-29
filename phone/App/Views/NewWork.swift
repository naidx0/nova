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
            Label("Project and computer", systemImage: "folder")
                .labelStyle(.iconOnly)
        }
        .accessibilityValue([places.computer, places.project].compactMap { $0 }.joined(separator: ", "))
        .accessibilityIdentifier("work.destination")
        .disabled(desk.locked)
    }

    fileprivate var projects: some View {
        ForEach(places.projects) { project in
            Button {
                desk.press(project.select(thread: thread))
            } label: {
                Text(verbatim: project.name)
                Text(verbatim: [project.computer, project.folder].compactMap { $0 }.joined(separator: ", "))
            }
            .accessibilityIdentifier("work.project")
        }
    }

    fileprivate var computers: some View {
        ForEach(places.computers, id: \.n) { computer in
            Button {
                desk.press(computer.select(thread: thread))
            } label: {
                Text(verbatim: computer.name)
                Text(verbatim: computer.words)
            }
            .accessibilityIdentifier("work.computer")
        }
    }
}

struct NewChatPrompt: View {
    let desk: PhoneDesk
    let places: WorkPlaces
    let thread: String

    var body: some View {
        let destination = WorkDestination(desk: desk, places: places, thread: thread)
        VStack(spacing: 4) {
            Text("What should we build?")
                .font(.title2.weight(.medium))
                .accessibilityAddTraits(.isHeader)
                .accessibilityIdentifier("work.prompt")
            if !places.projects.isEmpty {
                Menu {
                    destination.projects
                } label: {
                    Text(verbatim: places.project)
                        .font(.title2.weight(.semibold))
                        .underline(color: Ink.quiet)
                        .frame(minHeight: 44)
                }
                .accessibilityLabel("Project")
                .accessibilityValue(places.project)
                .accessibilityIdentifier("work.prompt.project")
            }
            if let computer = places.computer {
                Menu {
                    destination.computers
                } label: {
                    HStack(spacing: 7) {
                        Image(systemName: "desktopcomputer")
                            .imageScale(.small)
                        Text("on \(computer)")
                        Image(systemName: "chevron.right")
                            .font(.caption.weight(.semibold))
                    }
                    .font(.subheadline)
                    .foregroundStyle(Ink.quiet)
                    .frame(minHeight: 44)
                }
                .accessibilityLabel("Computer")
                .accessibilityValue(computer)
                .accessibilityIdentifier("work.prompt.computer")
                .disabled(places.computers.isEmpty)
            }
        }
        .multilineTextAlignment(.center)
        .buttonStyle(.plain)
        .tint(Ink.words)
        .disabled(desk.locked)
        .frame(maxWidth: .infinity)
        .padding(24)
    }
}

/// The draft and selected model come from the same Rust projection.
struct NewWork: View {
    let desk: PhoneDesk
    @Binding var choosing: Bool

    var body: some View {
        if let thread = desk.current, desk.asksWho || desk.model != nil || choosing {
            let model = (desk.model?.first).flatMap { $0.isEmpty ? nil : $0 } ?? "Choose model"
            ViewThatFits(in: .horizontal) {
                modelButton(model, thread: thread)
                ScrollView(.horizontal) {
                    modelButton(model, thread: thread)
                }
                .scrollIndicators(.hidden)
                .fixedSize(horizontal: false, vertical: true)
            }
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

    private func modelButton(_ model: String, thread: String) -> some View {
        Button {
            showModels(thread)
        } label: {
            HStack(spacing: 6) {
                Text(verbatim: model)
                    .foregroundStyle(Ink.words)
                if let effort = desk.model?.dropFirst().first, !effort.isEmpty {
                    Text(verbatim: effort)
                }
                Image(systemName: "chevron.down")
                    .imageScale(.small)
                    .accessibilityHidden(true)
            }
            .font(.footnote.weight(.medium))
            .foregroundStyle(Ink.quiet)
            .fixedSize()
            .frame(minWidth: 44, minHeight: 44, alignment: .leading)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Agent and model")
        .accessibilityValue((desk.model ?? []).filter { !$0.isEmpty }.joined(separator: ", "))
        .accessibilityIdentifier("work.model")
        .disabled(desk.locked)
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
            .disabled(desk.locked)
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
