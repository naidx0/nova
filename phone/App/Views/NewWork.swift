import SwiftUI

/// Keep the destination with the title. Each entry holds the exact address
/// projected by Rust so equal project names on two computers remain distinct.
struct WorkDestination: View {
    let desk: PhoneDesk
    let places: WorkPlaces
    let thread: String

    var body: some View {
        Menu {
            if !places.projects.isEmpty {
                Section("Project") {
                    ForEach(places.projects) { project in
                        Button {
                            desk.press(project.select(thread: thread))
                        } label: {
                            Text(project.name)
                            Text([project.computer, project.folder].compactMap { $0 }.joined(separator: ", "))
                        }
                        .accessibilityIdentifier("work.project")
                    }
                }
            }
            Section("Computer") {
                ForEach(places.computers, id: \.n) { computer in
                    Button {
                        desk.press(computer.select(thread: thread))
                    } label: {
                        Text(computer.name)
                        Text(computer.words)
                    }
                    .accessibilityIdentifier("work.computer")
                }
            }
        } label: {
            Label("Project and computer", systemImage: "folder")
                .labelStyle(.iconOnly)
        }
        .accessibilityValue([places.computer, places.project].compactMap { $0 }.joined(separator: ", "))
        .accessibilityIdentifier("work.destination")
        .disabled(desk.locked)
    }
}

/// The draft and selected model come from the same Rust projection.
struct NewWork: View {
    let desk: PhoneDesk
    @Binding var choosing: Bool

    var body: some View {
        if let thread = desk.current, desk.asksWho || desk.model != nil || choosing {
            Group {
                if let model = desk.model?.first, !model.isEmpty {
                    ViewThatFits(in: .horizontal) {
                        modelButton(model, thread: thread)
                        ScrollView(.horizontal) {
                            modelButton(model, thread: thread)
                        }
                        .scrollIndicators(.hidden)
                        .fixedSize(horizontal: false, vertical: true)
                    }
                } else {
                    Color.clear.frame(width: 0, height: 0)
                }
            }
            .padding(.horizontal, 12)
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
