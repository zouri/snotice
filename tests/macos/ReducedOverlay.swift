// swiftc src/platform/macos/*.swift tests/macos/ReducedOverlay.swift -o /tmp/snotice-motion-test
import AppKit

@main
struct ReducedOverlayTests {
  static func main() {
    let screen = NSRect(x: -1280, y: 120, width: 1280, height: 800)
    let visible = screen.insetBy(dx: 28, dy: 50)
    func layout(_ kind: OverlayKind, _ seconds: Double) -> ReducedOverlay {
      ReducedOverlay(kind: kind, seconds: seconds, screen: screen, visible: visible)
    }
    precondition(OverlayKind.barrage.duration(flash: 500, barrage: 10000) == 10)
    precondition(OverlayKind.barrage.duration(flash: 500, barrage: 400000) == 300)
    for kind: OverlayKind in [.full, .edge] {
      precondition(kind.duration(flash: 500, barrage: 10000) == 0.5)
      precondition(layout(kind, 0.1).frame == screen)
      precondition(layout(kind, 0.1).lifetime == 1)
      precondition(layout(kind, 300).lifetime == 5)
    }
    let barrage = layout(.barrage, 12)
    let movie = layout(.animation, 0.5)
    precondition(visible.contains(barrage.frame) && visible.contains(movie.frame))
    precondition(barrage.frame.midX == visible.midX && movie.frame.midX == visible.midX)
    precondition(barrage.frame.minY > movie.frame.maxY)
    precondition(barrage.lifetime == 8 && movie.lifetime == 4)
    for position in ["bottomLeft", "bottomRight", "center", "custom"] {
      let bounds = animationFrame(in: visible, video: CGSize(width: 960, height: 800),
                                  position: position, percent: 42)
      precondition(visible.contains(bounds))
    }
    print("Reduced overlay checks passed")
  }
}
