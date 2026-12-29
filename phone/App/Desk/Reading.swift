import Foundation

struct TalkArtifact: Decodable, Sendable, Equatable {
    let name: String
    let kind, file, url, fact: String?
    let old: Bool?
}

struct TalkPass: Decodable, Sendable, Equatable {
    let between, says: String
    let answer: Bool
    let more, stands, cancels: String?
}

struct TalkFile: Decodable, Sendable, Equatable {
    let path: String
    let lines: [Int]?
    var name: String { path.split(whereSeparator: { $0 == "/" || $0 == "\\" }).last.map(String.init) ?? path }

    init(from decoder: Decoder) throws {
        if let messageFile = try? decoder.singleValueContainer().decode(String.self) {
            path = messageFile
            lines = nil
        } else {
            var tuple = try decoder.unkeyedContainer()
            path = try tuple.decode(String.self)
            lines = [try tuple.decode(Int.self), try tuple.decode(Int.self)]
        }
    }
}

/// Layout boundaries for native views. Inline traits are interpreted by Foundation.
enum ReadingBlock: Sendable, Equatable {
    case heading(String), words(String), code(String), diff(String), table([[String]])

    static func parse(_ text: String) -> [Self] {
        let lines = text.components(separatedBy: "\n")
        var blocks = [Self]()
        var index = 0
        while index < lines.count {
            let line = lines[index]
            index += 1
            if line.isEmpty { continue }
            if line.hasPrefix("```") || line.hasPrefix("~~~") {
                let marker = line.prefix(while: { $0 == line.first })
                let language = line.dropFirst(marker.count).trimmingCharacters(in: .whitespaces)
                let start = index
                while index < lines.count && !lines[index].hasPrefix(marker) { index += 1 }
                let code = lines[start..<index].joined(separator: "\n")
                if index < lines.count { index += 1 }
                blocks.append(language == "diff" ? .diff(code) : .code(code))
            } else if line.contains("|"), index < lines.count, lines[index].contains("|"),
                      let header = tableHeader(line, separator: lines[index]) {
                index += 1
                var rows = [header]
                while index < lines.count && lines[index].contains("|") {
                    rows.append(cells(lines[index]))
                    index += 1
                }
                blocks.append(.table(rows))
            } else if line.hasPrefix("#"), line.drop(while: { $0 == "#" }).first == " " {
                blocks.append(.heading(String(line.drop(while: { $0 == "#" }).dropFirst())))
            } else if line.hasPrefix("- ") || line.hasPrefix("* ") {
                blocks.append(.words("• " + line.dropFirst(2)))
            } else {
                blocks.append(.words(line))
            }
        }
        return blocks
    }

    private static func tableHeader(_ line: String, separator: String) -> [String]? {
        let names = cells(line)
        let rule = cells(separator)
        guard !names.isEmpty, names.count == rule.count, rule.allSatisfy({
            let dashes = $0.trimmingCharacters(in: CharacterSet(charactersIn: ":"))
            return !dashes.isEmpty && dashes.allSatisfy { $0 == "-" }
        }) else { return nil }
        return names
    }

    private static func cells(_ line: String) -> [String] {
        var cells = [String]()
        var value = ""
        var escaped = false
        for c in line.trimmingCharacters(in: .whitespaces) {
            if escaped {
                if c != "|" { value.append("\\") }
                value.append(c)
                escaped = false
            } else if c == "\\" {
                escaped = true
            } else if c == "|" {
                cells.append(value.trimmingCharacters(in: .whitespaces))
                value = ""
            } else {
                value.append(c)
            }
        }
        if escaped { value.append("\\") }
        if cells.first == "" { cells.removeFirst() }
        if !value.isEmpty { cells.append(value.trimmingCharacters(in: .whitespaces)) }
        return cells
    }
}

/// Preserve the desk's chronological order, including work before the final
/// answer. Only the latest finished answer gets a persistent copy control.
struct Transcript {
    let rows: [TalkRow]
    var newest: String? {
        rows.last { $0.md == true && $0.live == false && $0.text?.isEmpty == false }?.id
    }
}

enum StreamingText {
    private static let markup = CharacterSet(charactersIn: "#*-_`[<~|\\\r")

    /// Mirror the completed reader's one view per nonempty line. Any markup
    /// needs the original paragraph boundaries until the full answer arrives.
    static func proseLines(_ text: String) -> [String]? {
        guard text.rangeOfCharacter(from: markup) == nil else { return nil }
        return text.utf8.split(separator: 10).map { String(decoding: $0, as: UTF8.self) }
    }

    /// Paragraph separators are ASCII. Split at byte boundaries so intermediate
    /// frames never have to segment the entire answer into grapheme clusters.
    static func blocks(_ text: String) -> [String] {
        let bytes = text.utf8
        var parts = [String]()
        var start = bytes.startIndex
        var cursor = start
        while cursor != bytes.endIndex, let lf = bytes[cursor...].firstIndex(of: 10) {
            cursor = bytes.index(after: lf)
            if cursor != bytes.endIndex && bytes[cursor] == 10 {
                parts.append(String(decoding: bytes[start..<lf], as: UTF8.self))
                cursor = bytes.index(after: cursor)
                start = cursor
            }
        }
        if parts.isEmpty { return [text] }
        parts.append(String(decoding: bytes[start...], as: UTF8.self))
        return parts
    }
}

/// Keep the immutable prefix across frames. A replacement (including after a
/// reconnect) invalidates the prefix if even one byte of a closed block differs.
struct ParagraphStream {
    let markdown: Bool
    private var previous = ""
    private var prose: Bool
    private var open = false
    private(set) var closedBytes = 0
    private(set) var blocks = [String]()

    init(markdown: Bool = false) {
        self.markdown = markdown
        prose = markdown
    }

    mutating func accept(_ text: String) {
        let bytes = text.utf8
        // An edit can also remove the only Markdown marker in the open tail.
        let keep = markdown && !prose ? previous.utf8.count : closedBytes
        if keep > bytes.count || !bytes.starts(with: previous.utf8.prefix(keep)) {
            self = Self(markdown: markdown)
        }
        if open { blocks.removeLast() }
        let suffix = String(decoding: bytes.dropFirst(closedBytes), as: UTF8.self)
        if prose, let lines = StreamingText.proseLines(suffix) {
            blocks.append(contentsOf: lines)
            open = !suffix.isEmpty && suffix.utf8.last != 10
        } else {
            if prose {
                // The first marker can change the meaning of earlier lines.
                prose = false
                blocks = StreamingText.blocks(text)
            } else {
                blocks.append(contentsOf: StreamingText.blocks(suffix))
            }
            open = true
        }
        closedBytes = bytes.count - (open ? blocks.last?.utf8.count ?? 0 : 0)
        previous = text
    }
}

/// A stable group of text views can keep its layout while the last group grows.
/// Slices preserve the original paragraph indices, including at group boundaries.
struct ParagraphGroup: Identifiable, Equatable {
    let lines: ArraySlice<String>
    let closed: Bool
    var id: Int { lines.startIndex }

    static func partition(_ lines: [String]) -> [Self] {
        let count = 16
        return stride(from: 0, to: lines.count, by: count).map { start in
            let end = min(start + count, lines.count)
            return Self(lines: lines[start..<end], closed: end < lines.count)
        }
    }
}
