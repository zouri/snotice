// swiftc src/platform/macos/*.swift tests/macos/AnimationMedia.swift -o /tmp/snotice-animation-test
import Foundation

@main
struct AnimationLibraryTests {
  static func main() async throws {
    let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: directory) }
    let source = AnimationLibrary.builtins.appendingPathComponent("speed.mov")
    let name = try await AnimationLibrary.importFile(source, into: directory)
    precondition(name == source.lastPathComponent)
    await withCheckedContinuation { done in
      DispatchQueue.global().async {
        for id in ["speed", "dragon", "portal", "royal"] {
          var count = 0
          let duration = animationFrames("builtin:" + id, true, &count) { context, pixels, width, height in
            precondition(width > 0 && height > 0)
            let bytes = pixels.assumingMemoryBound(to: UInt8.self)
            let alpha = stride(from: 3, to: width * height * 4, by: 4).map { bytes[$0] }
            precondition(alpha.contains(0) && alpha.contains(where: { $0 > 0 }))
            context.assumingMemoryBound(to: Int.self).pointee += 1
            return true
          }
          precondition(duration > 0 && count == 1)
        }
        done.resume()
      }
    }
    print("Animation import and poster checks passed")
  }
}
