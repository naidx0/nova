import SwiftUI

struct AnswerText: View {
    let text: String
    let rowID: String
    let markdown: Bool
    let live: Bool?
    let paragraphs: [String]?

    private var readingBlocks: [ReadingBlock] {
        #if DEBUG && targetEnvironment(simulator)
        FrameProbe.measure(.readBlocks) { ReadingBlock.parse(text) }
        #else
        ReadingBlock.parse(text)
        #endif
    }

    var body: some View {
        // Completed paragraphs keep their layout as the last one grows.
        if let blocks = paragraphs, blocks.count > 1 {
            VStack(alignment: .leading, spacing: 10) {
                ForEach(blocks.indices, id: \.self) { index in
                    LiveParagraph(text: blocks[index], rowID: rowID, index: index, closed: index + 1 < blocks.count).equatable()
                }
            }
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier((live == true ? "words." : "reply.") + rowID)
        } else if markdown && live == false && text.contains("\n") {
            VStack(alignment: .leading, spacing: 10) {
                ForEach(Array(readingBlocks.enumerated()), id: \.offset) { _, block in
                    switch block {
                    case .words(let words): InlineWords(text: words)
                    case .heading(let heading):
                        InlineWords(text: heading).font(.headline).accessibilityAddTraits(.isHeader)
                    case .code(let code): CodeText(code: code)
                    case .diff(let diff): ChangeCard(diff: diff)
                    case .table(let rows): AnswerTable(rows: rows)
                    }
                }
            }
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("reply." + rowID)
        } else if markdown && live == false {
            InlineWords(text: text)
                .accessibilityIdentifier("reply." + rowID)
        } else {
            Text(verbatim: text)
                .accessibilityIdentifier("words." + rowID)
        }
    }
}

private struct LiveParagraph: View, Equatable {
    let text: String

    let rowID: String
    let index: Int
    let closed: Bool

    var body: some View {
        #if DEBUG && targetEnvironment(simulator)
        let _ = FrameProbe.renderedBlock(rowID, index, closed: closed)
        #endif
        Text(verbatim: text)
    }
}

private struct InlineWords: View {
    let text: String

    var body: some View {
        #if DEBUG && targetEnvironment(simulator)
        FrameProbe.measure(.inlineText) { formatted }
        #else
        formatted
        #endif
    }

    @ViewBuilder private var formatted: some View {
        if text.contains(where: { #"*_`[<~\"#.contains($0) }) {
            Text(attributed)
        } else {
            Text(verbatim: text)
        }
    }

    private var attributed: AttributedString {
        let options = AttributedString.MarkdownParsingOptions(interpretedSyntax: .inlineOnlyPreservingWhitespace)
        guard var value = try? AttributedString(markdown: text, options: options) else {
            return AttributedString(text)
        }
        // Inline styling never gives an agent a way to open an app or fetch an image.
        value.link = nil
        return value
    }
}

private struct AnswerTable: View {
    let rows: [[String]]
    @ScaledMetric private var columnWidth: CGFloat = 200

    var body: some View {
        ScrollView(.horizontal) {
            Grid(alignment: .leading, horizontalSpacing: 20, verticalSpacing: 12) {
                ForEach(rows.indices, id: \.self) { i in
                    GridRow(alignment: .top) {
                        ForEach(rows[i].indices, id: \.self) { j in
                            InlineWords(text: rows[i][j])
                                .fontWeight(i == 0 ? .semibold : .regular)
                                .frame(maxWidth: columnWidth, alignment: .leading)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                    }
                    .accessibilityElement(children: .combine)
                    if i == 0 { Divider().gridCellUnsizedAxes(.horizontal) }
                }
            }
            .padding(14)
        }
        .background(Ink.raised, in: .rect(cornerRadius: 14))
    }
}

struct CodeText: View {
    let code: String

    var body: some View {
        ScrollView(.horizontal) {
            Text(verbatim: code)
                .font(.callout.monospaced())
                .textSelection(.enabled)
                .padding(14)
        }
        .background(Ink.raised, in: .rect(cornerRadius: 14))
    }
}

struct ChangeCard: View {
    let diff: String
    @State private var showing = false
    @Namespace private var source

    var body: some View {
        Button { showing = true } label: {
            HStack {
                Label("Changes", systemImage: "plus.forwardslash.minus")
                Spacer()
                Image(systemName: "chevron.right").accessibilityHidden(true)
            }
            .frame(minHeight: 44)
            .padding(.horizontal, 14)
            .padding(.vertical, 6)
            .background(Ink.raised, in: .rect(cornerRadius: 14))
        }
        .matchedTransitionSource(id: "change", in: source)
        .sheet(isPresented: $showing) {
            NavigationStack {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 2) {
                        ForEach(Array(diff.components(separatedBy: "\n").enumerated()), id: \.offset) { _, line in
                            DiffLine(line: line)
                        }
                    }
                    .padding(.vertical)
                    .textSelection(.enabled)
                }
                .navigationTitle("Changes")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar { Button("Done") { showing = false } }
            }
            .presentationDetents([.medium, .large])
            .navigationTransition(.zoom(sourceID: "change", in: source))
        }
    }
}

private struct DiffLine: View {
    let line: String

    private var tint: Color {
        if line.hasPrefix("--- ") || line.hasPrefix("+++ ") || line.hasPrefix("@@") { return Ink.quiet }
        if line.hasPrefix("+") { return Ink.working }
        if line.hasPrefix("-") { return Ink.stopped }
        return Ink.answer
    }

    var body: some View {
        Text(verbatim: line)
            .font(.callout.monospaced())
            .foregroundStyle(tint)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 16)
            .padding(.vertical, 3)
            .background(tint.opacity(0.07))
    }
}

struct CopyAnswer: View {
    let text: String
    @State private var copied = false

    var body: some View {
        Button {
            UIPasteboard.general.string = text
            copied = true
        } label: {
            Label(copied ? "Copied" : "Copy", systemImage: copied ? "checkmark" : "doc.on.doc")
                .labelStyle(.iconOnly)
                .font(.callout)
                .foregroundStyle(Ink.quiet)
                .frame(minWidth: 44, minHeight: 44)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(copied ? "Answer copied" : "Copy answer")
        .sensoryFeedback(.success, trigger: copied) { _, copied in copied }
        .task(id: copied) {
            guard copied else { return }
            do { try await Task.sleep(for: .seconds(2)) }
            catch { return }
            copied = false
        }
    }
}
