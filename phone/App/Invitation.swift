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

    #if DEBUG || (NOVA_WALK && targetEnvironment(simulator))
    // The desktop QR carries only the HTTPS page and invitation fragment.
    var fixtureQR: String {
        "https://phone.example/" + link.dropFirst("nova://join/".count)
    }
    #endif

    static func accepts(_ digits: String) -> Bool {
        digits.utf8.count == 6 && digits.utf8.allSatisfy { (48...57).contains($0) }
    }
}

/// Only one camera state is visible. Late callbacks after a failure must
/// wait for a fresh attempt, and a denied camera goes straight to the link.
enum PairingScreen: Equatable {
    case opening, scanning, failed, manual

    init(scan: Bool, hasLink: Bool) {
        self = scan && !hasLink ? .opening : .manual
    }

    static func camera(granted: Bool, available: Bool) -> Self {
        guard granted else { return .manual }
        return available ? .scanning : .failed
    }

    mutating func retry() {
        if self == .failed { self = .opening }
    }

    mutating func receive(_ text: String) -> Invitation? {
        guard self == .manual || self == .scanning else { return nil }
        let invitation = Invitation(text)
        if invitation == nil && self == .scanning { self = .failed }
        return invitation
    }
}
