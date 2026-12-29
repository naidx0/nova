import SwiftUI

struct WorkStep: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    let row: TalkRow
    let desk: PhoneDesk

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if row.bare == true {
                headline
            } else {
                Button {
                    if let thread = row.thread {
                        desk.open(thread)
                    } else {
                        desk.press(.init(action: .unfold, thread: desk.current, row: row.id))
                    }
                } label: {
                    HStack {
                        headline
                        Spacer(minLength: 2)
                        Image(systemName: "chevron.right")
                            .font(.footnote)
                            .rotationEffect(.degrees(row.open == true ? 90 : 0))
                            .accessibilityHidden(true)
                    }
                    .frame(minHeight: 44)
                    .contentShape(Rectangle())
                }
                .accessibilityValue(row.thread != nil ? "" : row.open == true ? "Expanded" : "Collapsed")
                .disabled(desk.locked)
            }
            if let last = row.last { CodeText(code: last) }
            if row.open == true {
                if let whole = row.whole { CodeText(code: whole) }
                if let output = row.out, !output.isEmpty {
                    if row.changed == true { ChangeCard(diff: output, totals: row.lines) }
                    else { CodeText(code: output) }
                }
            }
        }
        .animation(reduceMotion ? .easeOut(duration: 0.12) : .smooth(duration: 0.24), value: row.open)
        .font(.subheadline)
        .foregroundStyle(row.wrong == true ? Ink.stopped : Ink.quiet)
        .padding(.leading, row.inside == nil ? 0 : 12)
    }

    private var headline: some View {
        VStack(alignment: .leading, spacing: 4) {
            if let fold = row.fold {
                Text([fold, row.about].compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: ", "))
                    .lineLimit(row.open == true ? nil : 2)
            } else {
                Text([row.line, row.verb, row.thing, row.times].compactMap { $0 }.joined(separator: " "))
                    .lineLimit(row.open == true ? nil : 2)
                if let detail = row.result ?? row.about, !detail.isEmpty {
                    Text(detail).font(.footnote)
                }
            }
            if let lines = row.lines, !(row.open == true && row.changed == true && row.out?.isEmpty == false) {
                Counts(lines: lines)
            }
        }
        .multilineTextAlignment(.leading)
    }
}

struct Counts: View {
    let lines: [Int]

    var body: some View {
        if lines.count == 2 {
            HStack(spacing: 8) {
                Text("+\(lines[0])").foregroundStyle(Ink.working)
                Text("−\(lines[1])").foregroundStyle(Ink.stopped)
            }
            .monospacedDigit()
            .font(.footnote)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("\(lines[0]) added, \(lines[1]) removed")
        }
    }
}

struct FileSummary: View {
    let files: [TalkFile]
    @State private var showing = false

    var body: some View {
        Button { showing = true } label: {
            HStack {
                FileHeading(title: files.count == 1 ? files[0].name : "\(files.count) files",
                            lines: files.count == 1 ? files[0].lines : nil)
                Image(systemName: "chevron.right").font(.footnote).accessibilityHidden(true)
            }
            .frame(minHeight: 44)
            .padding(.horizontal, 14)
            .padding(.vertical, 6)
            .background(Ink.raised, in: .rect(cornerRadius: 14))
        }
        .sheet(isPresented: $showing) {
            NavigationStack {
                List(files.indices, id: \.self) { index in
                    let file = files[index]
                    FileHeading(title: file.path, lines: file.lines)
                        .textSelection(.enabled)
                }
                .scrollContentBackground(.hidden)
                .navigationTitle("Files")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar { Button("Done") { showing = false } }
            }
            .presentationDetents([.medium, .large])
        }
    }
}

struct PassedMessages: View {
    let row: TalkRow
    let passes: [TalkPass]
    let desk: PhoneDesk

    var body: some View {
        ForEach(passes.indices, id: \.self) { index in
            let pass = passes[index]
            if row.opens == true {
                Button {
                    desk.press(.init(action: .unfold, thread: desk.current, row: row.id))
                } label: {
                    HStack {
                        message(pass)
                        Spacer()
                        Image(systemName: row.open == true ? "chevron.down" : "chevron.right")
                            .accessibilityHidden(true)
                    }
                    .frame(minHeight: 44)
                }
                .disabled(desk.locked)
            } else {
                message(pass)
            }
            if let item = pass.cancels {
                Button("Cancel") {
                    desk.press(.init(action: .takeBack, thread: desk.current, item: item))
                }
                .disabled(desk.locked)
            }
        }
        if let output = row.out { Text(verbatim: output).textSelection(.enabled) }
    }

    private func message(_ pass: TalkPass) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Label([pass.between, pass.more].compactMap { $0 }.joined(separator: " "),
                  systemImage: pass.answer ? "arrow.backward" : "arrow.forward")
                .font(.footnote).foregroundStyle(Ink.quiet)
            Text(pass.says)
            if let stands = pass.stands {
                Text(stands).font(.footnote).foregroundStyle(Ink.quiet)
            }
        }
        .multilineTextAlignment(.leading)
    }
}
