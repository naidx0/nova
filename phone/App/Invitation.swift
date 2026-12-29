import Foundation

/// Take only the invitation fragment. Never load the QR page or send its address to the computer.
struct Invitation: Sendable {
    let link: String

    init?(_ input: String) {
        let value = input.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let parts = URLComponents(string: value),
              let host = parts.host, !host.isEmpty,
              parts.user == nil, parts.password == nil, parts.query == nil,
              let fragment = parts.percentEncodedFragment,
              fragment.utf8.count == 97 else { return nil }
        switch parts.scheme?.lowercased() {
        case "nova":
            guard host == "join", parts.port == nil, parts.percentEncodedPath == "/" else { return nil }
        case "https": break
        default: return nil
        }
        for (index, byte) in fragment.utf8.enumerated() {
            switch (index, byte) {
            case (64, 46): continue
            case (64, _): return nil
            case (_, 48...57), (_, 65...70), (_, 97...102): continue
            default: return nil
            }
        }
        link = "nova://join/#" + fragment.lowercased()
    }

    #if DEBUG
    // The desktop QR carries only the HTTPS page and invitation fragment.
    var fixtureQR: String {
        "https://phone.example/" + link.dropFirst("nova://join/".count)
    }
    #endif

    static func accepts(_ digits: String) -> Bool {
        digits.utf8.count == 6 && digits.utf8.allSatisfy { (48...57).contains($0) }
    }
}
