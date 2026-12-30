// swiftc src/*.swift tests/ReducedOverlay.swift -o /tmp/snotice-motion-test
import AppKit

@main
struct ReducedOverlayTests {
  static func main() {
    let screen = NSRect(x: -1280, y: 120, width: 1280, height: 800)
    let visible = screen.insetBy(dx: 28, dy: 50)
    func layout(_ kind: Int32, _ seconds: Double) -> ReducedOverlay {
      ReducedOverlay(kind: kind, seconds: seconds, screen: screen, visible: visible)
    }
    for kind: Int32 in [1, 2] {
      precondition(layout(kind, 0.1).frame == screen)
      precondition(layout(kind, 0.1).lifetime == 1)
      precondition(layout(kind, 300).lifetime == 5)
    }
    let barrage = layout(3, 12)
    let movie = layout(4, 0.5)
    precondition(visible.contains(barrage.frame) && visible.contains(movie.frame))
    precondition(barrage.frame.midX == visible.midX && movie.frame.midX == visible.midX)
    precondition(barrage.frame.minY > movie.frame.maxY)
    precondition(barrage.lifetime == 8 && movie.lifetime == 4)
    print("Reduced overlay checks passed")
  }
}
