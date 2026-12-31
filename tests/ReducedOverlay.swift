// swiftc src/platform/macos/*.swift tests/ReducedOverlay.swift -o /tmp/snotice-motion-test
import AppKit

@main
struct ReducedOverlayTests {
  static func main() {
    let screen = NSRect(x: -1280, y: 120, width: 1280, height: 800)
    let visible = screen.insetBy(dx: 28, dy: 50)
    let movie = reducedMovieFrame(in: visible)
    precondition(visible.contains(movie))
    precondition(movie.midX == visible.midX && movie.minY == visible.minY + 20)
    for position in ["bottomLeft", "bottomRight", "center", "custom"] {
      let bounds = animationFrame(in: visible, video: CGSize(width: 960, height: 800),
                                  position: position, percent: 42)
      precondition(visible.contains(bounds))
    }
    print("Reduced overlay checks passed")
  }
}
