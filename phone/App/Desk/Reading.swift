import Foundation

struct TalkArtifact: Decodable, Sendable {
    let name: String
    let kind, file, url, fact: String?
    let old: Bool?
}

struct TalkPass: Decodable, Sendable {
    let between, says: String
    let answer: Bool
    let more, stands, cancels: String?
}

struct TalkFile: Decodable, Sendable {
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
