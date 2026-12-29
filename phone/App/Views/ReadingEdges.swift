import SwiftUI

/// Keep the last few points of moving text out of the glass controls.
/// A small overlay lets the scrolling content keep its native rendering path.
struct ReadingEdges: ViewModifier {
    @AppStorage("ultraDark") private var ultra = false
    @Environment(\.accessibilityReduceTransparency) private var solid

    func body(content: Content) -> some View {
        content
            .clipped()
            .overlay(alignment: .top) { fade(from: .top, to: .bottom) }
            .overlay(alignment: .bottom) { fade(from: .bottom, to: .top) }
    }

    @ViewBuilder private func fade(from: UnitPoint, to: UnitPoint) -> some View {
        if !solid {
            let color = ultra ? Ink.ultra : Ink.page
            LinearGradient(colors: [color, color.opacity(0)], startPoint: from, endPoint: to)
                .frame(height: 10)
                .allowsHitTesting(false)
                .accessibilityHidden(true)
        }
    }
}
