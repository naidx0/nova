import SwiftUI

struct ChangeCard: View {
    let diff: String
    var totals: [Int]?
    @State private var showing = false
    @Namespace private var source
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        let files = ChangeLayout.files(diff)
        let title = files.count > 1 ? "\(files.count) files" : files.first?.path ?? "Changes"
        let counts = totals ?? [files.reduce(0) { $0 + $1.counts[0] }, files.reduce(0) { $0 + $1.counts[1] }]
        Button { showing = true } label: {
            HStack {
                FileHeading(title: title, lines: counts)
                Image(systemName: "chevron.right").font(.footnote).accessibilityHidden(true)
            }
            .frame(minHeight: 44)
            .padding(.horizontal, 14)
            .padding(.vertical, 6)
            .background(Ink.raised, in: .rect(cornerRadius: 16))
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("Changes")
        .matchedTransitionSource(id: "change", in: source)
        .sheet(isPresented: $showing) {
            NavigationStack {
                List {
                    ForEach(files.indices, id: \.self) { index in
                        let file = files[index]
                        Section {
                            FileHeading(title: file.path ?? "Changes",
                                        lines: files.count == 1 ? counts : file.counts)
                                .accessibilityAddTraits(.isHeader)
                                .listRowSeparator(.hidden)
                            ForEach(file.rows.indices, id: \.self) { line in
                                DiffLine(row: file.rows[line])
                            }
                        }
                    }
                }
                .listStyle(.insetGrouped)
                .scrollContentBackground(.hidden)
                .environment(\.defaultMinListRowHeight, 0)
                .navigationTitle("Changes")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar { Button("Done") { showing = false } }
            }
            .presentationDetents(size.isAccessibilitySize || files.count > 1 ? [.large] : [.medium, .large])
            .presentationDragIndicator(.visible)
            .navigationTransition(.zoom(sourceID: "change", in: source))
        }
    }
}

struct FileHeading: View {
    let title: String
    let lines: [Int]?
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        let layout = size.isAccessibilitySize ? AnyLayout(VStackLayout(alignment: .leading, spacing: 6)) :
            AnyLayout(HStackLayout(spacing: 10))
        layout {
            Label(title, systemImage: "doc")
                .font(.subheadline.weight(.medium))
                .foregroundStyle(Ink.words)
                .multilineTextAlignment(.leading)
                .frame(maxWidth: .infinity, alignment: .leading)
            if let lines { Counts(lines: lines).layoutPriority(1) }
        }
        .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
        .accessibilityElement(children: .combine)
    }
}

private struct DiffLine: View {
    let row: ChangeLayout.Row

    private var tint: Color {
        if row.text.first == "+" { return Ink.working }
        if row.text.first == "-" { return Ink.stopped }
        return row.number == nil ? Ink.quiet : Ink.answer
    }

    private var action: String {
        if row.text.first == "+" { return "Added" }
        if row.text.first == "-" { return "Removed" }
        return ""
    }

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            if let number = row.number {
                Text(verbatim: String(number))
                    .font(.caption.monospacedDigit())
                    .foregroundStyle(Ink.quiet)
                    .frame(minWidth: 24, alignment: .trailing)
                    .accessibilityLabel("Line \(number)")
            }
            Text(verbatim: row.text)
                .font(.footnote.monospaced())
                .foregroundStyle(tint)
                .fixedSize(horizontal: false, vertical: true)
                .textSelection(.enabled)
                .accessibilityLabel(action.isEmpty ? row.text : action + " " + row.text.dropFirst())
        }
        .listRowInsets(EdgeInsets(top: 5, leading: 12, bottom: 5, trailing: 12))
        .listRowSeparator(.hidden)
        .listRowBackground(tint.opacity(0.09))
        .accessibilityElement(children: .combine)
    }
}
