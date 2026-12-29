import Foundation

/// Presentation for an agent's fenced diff or a step's visible output. These
/// are gutters for this excerpt, never totals for the actual working tree.
enum ChangeLayout {
    struct Row {
        let text: String
        let number: Int?
    }

    struct File {
        var path: String?
        var rows = [Row]()
        var counts = [0, 0]
    }

    private struct Gutter {
        var next: Int
        var left: Int

        init?(_ range: Substring) {
            let parts = range.split(separator: ",", maxSplits: 1, omittingEmptySubsequences: false)
            guard let start = UInt32(parts[0]),
                  let length = UInt32(parts.count == 1 ? "1" : parts[1]) else { return nil }
            next = Int(start)
            left = Int(length)
        }

        mutating func take() -> Int? {
            guard left > 0 else { return nil }
            defer {
                left -= 1
                next += 1
            }
            return next
        }
    }

    static func files(_ diff: String) -> [File] {
        let lines = diff.split(omittingEmptySubsequences: false, whereSeparator: \.isNewline)
        var result = [File]()
        var file = File()
        var before: Gutter?
        var after: Gutter?
        var index = 0
        while index < lines.count {
            let line = lines[index]
            index += 1
            var number: Int?
            if line.hasPrefix("diff --git ") {
                if !file.rows.isEmpty || file.path != nil { result.append(file) }
                file = File()
                before = nil
                after = nil
            } else if line.hasPrefix("--- "), index < lines.count, lines[index].hasPrefix("+++ "),
                      (before?.left ?? 0) == 0, (after?.left ?? 0) == 0 {
                if file.path != nil {
                    result.append(file)
                    file = File()
                }
                let old = line.dropFirst(4).prefix { $0 != "\t" }
                let new = lines[index].dropFirst(4).prefix { $0 != "\t" }
                let name = new == "/dev/null" ? old : new
                file.path = String(name.hasPrefix("a/") || name.hasPrefix("b/") ? name.dropFirst(2) : name)
                index += 1
                continue
            } else if line.hasPrefix("@@") {
                before = nil
                after = nil
                let pieces = line.split(separator: " ", maxSplits: 4)
                if pieces.count >= 4, pieces[0] == "@@", pieces[3] == "@@",
                   pieces[1].first == "-", pieces[2].first == "+",
                   let old = Gutter(pieces[1].dropFirst()), let new = Gutter(pieces[2].dropFirst()) {
                    before = old
                    after = new
                }
            } else if line.first == "+" {
                file.counts[0] += 1
                number = after?.take()
            } else if line.first == "-" {
                file.counts[1] += 1
                number = before?.take()
            } else if line.first == " " {
                _ = before?.take()
                number = after?.take()
            }
            file.rows.append(Row(text: String(line), number: number))
        }
        result.append(file)
        return result
    }
}
