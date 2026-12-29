import SwiftUI

/// The soft outline and eye proportions from window/src/signs/face.rs.
struct NovaFace: View {
    var lookingUp = false
    var color: Color = .white
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        GeometryReader { proxy in
            let size = min(proxy.size.height, proxy.size.width)
            Outline().fill(color)
                .overlay {
                    HStack(spacing: size * 0.156) {
                        ForEach(0..<2) { _ in
                            Capsule().fill(.black).frame(width: size * 0.074, height: size * 0.19)
                        }
                    }
                    .offset(y: -size * (lookingUp ? 0.15 : 0.04))
                    .animation(reduceMotion ? nil : .smooth, value: lookingUp)
                }
                .frame(width: size, height: size)
        }
        .aspectRatio(1, contentMode: .fit)
        .accessibilityHidden(true)
    }

    private struct Outline: Shape {
        func path(in rect: CGRect) -> Path {
            let a = atan(15.63 / 46.0 as Double)
            let q = Double.pi / 2
            var corners: [CGPoint] = []
            for i in 0..<4 {
                for (angle, radius) in [(a, 1.0), (q / 2, 0.76), (q - a, 1.0), (q, 0.62)] {
                    let theta = angle + Double(i) * q
                    let r = rect.width * 0.5 * (1 + 0.34 * (radius - 1))
                    corners.append(CGPoint(x: rect.midX + cos(theta) * r, y: rect.midY + sin(theta) * r))
                }
            }
            func middle(_ index: Int) -> CGPoint {
                let l = corners[index], r = corners[(index + 1) % corners.count]
                return CGPoint(x: (l.x + r.x) / 2, y: (l.y + r.y) / 2)
            }
            var path = Path()
            path.move(to: middle(corners.count - 1))
            for index in corners.indices {
                path.addQuadCurve(to: middle(index), control: corners[index])
            }
            path.closeSubpath()
            return path
        }
    }
}
