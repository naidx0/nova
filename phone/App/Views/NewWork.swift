import SwiftUI

/// A computer or project can change the models on offer. The rows below always
/// come from the same Rust projection as the composer's draft.
struct NewWork: View {
    let desk: PhoneDesk
    @State private var choosing = false
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        if let thread = desk.current, desk.places != nil || desk.asksWho || desk.model != nil {
            Group {
                if size.isAccessibilitySize {
                    Menu {
                        options(thread)
                    } label: {
                        Label("Session settings", systemImage: "slider.horizontal.3")
                            .labelStyle(.iconOnly).frame(minWidth: 48, minHeight: 48)
                    }
                    .accessibilityValue([desk.places?.computer, desk.places?.project, desk.model?.first]
                        .compactMap { $0 }.joined(separator: ", "))
                    .accessibilityIdentifier("work.settings")
                } else {
                    HStack(spacing: 12) { options(thread) }
                }
            }
            .padding(.horizontal, 6)
            .font(.footnote)
            .tint(Ink.quiet)
            .disabled(desk.locked)
            .onChange(of: desk.asksWho, initial: true) { _, asks in
                if asks { showModels(thread) }
            }
            .sheet(isPresented: $choosing) {
                ModelSheet(desk: desk, thread: thread)
                    .presentationDetents([.medium, .large])
            }
        }
    }

    private func showModels(_ thread: String) {
        choosing = desk.press(.init(action: .models, thread: thread))
    }

    @ViewBuilder
    private func options(_ thread: String) -> some View {
        if let places = desk.places {
            Menu {
                ForEach(places.computers, id: \.n) { computer in
                    Button {
                        desk.press(computer.select(thread: thread))
                    } label: {
                        Text(computer.name)
                        Text(computer.words)
                    }
                }
            } label: {
                WorkLabel(name: places.computer ?? "Computer", sign: "desktopcomputer")
            }
            .accessibilityLabel("Computer")
            .accessibilityValue(places.computer ?? "")
            .accessibilityIdentifier("work.computer")

            Menu {
                ForEach(places.projects) { project in
                    Button {
                        desk.press(project.select(thread: thread))
                    } label: {
                        Text(project.name)
                        Text([project.computer, project.folder].compactMap { $0 }.joined(separator: ", "))
                    }
                }
            } label: {
                WorkLabel(name: places.project, sign: "folder")
            }
            .accessibilityLabel("Project")
            .accessibilityValue(places.project)
            .accessibilityIdentifier("work.project")
        }
        if let names = desk.model {
            let model = names.filter { !$0.isEmpty }.joined(separator: ", ")
            Button {
                showModels(thread)
            } label: {
                WorkLabel(name: model, sign: "cpu")
            }
            .accessibilityLabel("Agent and model")
            .accessibilityValue(model)
            .accessibilityIdentifier("work.model")
        }
    }
}

private struct WorkLabel: View {
    let name: String
    let sign: String

    var body: some View {
        Label(name, systemImage: sign).fixedSize(horizontal: false, vertical: true)
        .frame(minWidth: 44, maxWidth: .infinity, minHeight: 44, alignment: .leading)
        .contentShape(Rectangle())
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
