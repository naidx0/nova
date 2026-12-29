import SwiftUI

/// Desktop signs are vector templates. Their enclosing control owns its label.
struct NovaGlyph: View {
    let name: String
    let size: CGFloat

    init(_ name: String, size: CGFloat) {
        self.name = name
        self.size = size
    }

    var body: some View {
        Image("nova-" + name)
            .renderingMode(.template)
            .resizable()
            .scaledToFit()
            .frame(width: size, height: size)
            .accessibilityHidden(true)
    }
}

/// The same agent should be recognizable on the list and in the conversation.
struct AgentMark: View {
    let agent: String?

    var body: some View {
        if let name = agent?.lowercased(), let color = ink(for: name) {
            Image("agent-" + name)
                .renderingMode(.template)
                .resizable()
                .scaledToFit()
                .foregroundStyle(color)
                .accessibilityHidden(true)
        } else {
            Image("nova-terminal")
                .renderingMode(.template)
                .resizable()
                .scaledToFit()
                .foregroundStyle(Ink.quiet)
                .accessibilityHidden(true)
        }
    }

    private func ink(for agent: String) -> Color? {
        switch agent {
        case "claude": Ink.claude
        case "codex": Ink.codex
        case "grok": Ink.grok
        case "antigravity": .mint
        case "omp": .yellow
        case "devin": .purple
        default: nil
        }
    }
}

/// The desk supplies the asset name. A device line inherits its text tint.
struct DeviceSign: View {
    let name: String?
    var row = false

    var body: some View {
        if let name { NovaGlyph(name, size: row ? 22 : 16) }
    }
}
