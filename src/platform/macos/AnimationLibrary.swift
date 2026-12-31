import AppKit
import AVFoundation
import UniformTypeIdentifiers

enum AnimationLibrary {
  // Only bridge synchronous background callers. Never block AppKit or a Swift task.
  static func onWorker<T>(_ operation: @escaping () async throws -> T) throws -> T {
    precondition(!Thread.isMainThread)
    let done = DispatchSemaphore(value: 0)
    var result: Result<T, Error>!
    Task.detached {
      do { result = .success(try await operation()) }
      catch { result = .failure(error) }
      done.signal()
    }
    done.wait()
    return try result.get()
  }

  static let custom = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
    .appendingPathComponent("net.zouri.snotice/Effects", isDirectory: true)
  static let maxDuration = 30.0

  static var builtins: URL {
    if Bundle.main.bundleURL.pathExtension == "app", let resources = Bundle.main.resourceURL {
      return resources.appendingPathComponent("Effects", isDirectory: true)
    }
    // cargo run has no app bundle. build.rs supplies an absolute source path.
    let source = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
    return source.appendingPathComponent("../../../assets/effects", isDirectory: true).standardizedFileURL
  }

  private static func validFile(_ url: URL) -> Bool {
    guard url.pathExtension.lowercased() == "mov", !url.lastPathComponent.hasPrefix("."),
          let info = try? url.resourceValues(forKeys: [.isRegularFileKey, .isSymbolicLinkKey, .fileSizeKey]),
          info.isRegularFile == true, info.isSymbolicLink == false, let size = info.fileSize else { return false }
    return size > 0 && size <= 200 * 1024 * 1024
  }

  static func files() -> [String] {
    let urls = try? FileManager.default.contentsOfDirectory(at: custom,
      includingPropertiesForKeys: [.isRegularFileKey, .isSymbolicLinkKey, .fileSizeKey], options: .skipsHiddenFiles)
    return (urls ?? []).filter(validFile).map(\.lastPathComponent)
      .sorted { $0.localizedStandardCompare($1) == .orderedAscending }
  }

  static func resolve(_ id: String) -> URL? {
    let parts = id.split(separator: ":", maxSplits: 1, omittingEmptySubsequences: false)
    guard parts.count == 2, !parts[1].contains("/"), !parts[1].contains("\0"),
          !parts[1].hasPrefix(".") else { return nil }
    let url: URL
    switch parts[0] {
    case "builtin" where ["speed", "dragon", "royal", "portal"].contains(parts[1]):
      url = builtins.appendingPathComponent(String(parts[1]) + ".mov")
    case "custom":
      url = custom.appendingPathComponent(String(parts[1]))
    default: return nil
    }
    return validFile(url) ? url : nil
  }

  static func asset(_ url: URL) -> AVURLAsset {
    AVURLAsset(url: url, options: [AVURLAssetReferenceRestrictionsKey: AVAssetReferenceRestrictions.forbidAll.rawValue])
  }

  static func importFile(_ url: URL, into directory: URL = custom, replacing file: String? = nil) async throws -> String {
    func invalid(_ message: String) -> NSError {
      NSError(domain: "SNotice", code: 6, userInfo: [NSLocalizedDescriptionKey: message])
    }
    guard validFile(url) else { throw invalid("请选择不超过 200 MB 的 MOV 视频文件") }
    let movie = asset(url)
    let tracks = try await movie.loadTracks(withMediaType: .video)
    guard try await movie.load(.isPlayable), tracks.count == 1, let video = tracks.first,
          try await video.load(.isSelfContained),
          try await video.load(.mediaCharacteristics).contains(.containsAlphaChannel) else {
      throw invalid("请选择带 Alpha 透明通道的 MOV 视频（HEVC Alpha 或 ProRes 4444）")
    }
    let duration = try await movie.load(.duration).seconds
    guard duration > 0, duration <= maxDuration else { throw invalid("动画时长需在 30 秒以内") }
    let size = try await video.load(.naturalSize)
    guard max(size.width, size.height) <= 4096 else {
      throw invalid("动画宽高不能超过 4096 像素")
    }
    // Decode a frame before committing the import, not on the AppKit thread.
    let generator = AVAssetImageGenerator(asset: movie)
    generator.maximumSize = CGSize(width: 256, height: 256)
    _ = try await generator.image(at: CMTime(seconds: duration / 2, preferredTimescale: 600))

    let fs = FileManager.default
    try fs.createDirectory(at: directory, withIntermediateDirectories: true)
    if let file {
      guard let target = resolve("custom:" + file) else { throw invalid("自定义动画不存在") }
      let temp = directory.appendingPathComponent("." + UUID().uuidString)
      defer { try? fs.removeItem(at: temp) }
      try fs.copyItem(at: url, to: temp)
      _ = try fs.replaceItemAt(target, withItemAt: temp)
      return file
    }
    var destination = directory.appendingPathComponent(url.lastPathComponent)
    var suffix = 2
    while fs.fileExists(atPath: destination.path) {
      if validFile(destination), fs.contentsEqual(atPath: url.path, andPath: destination.path) {
        return destination.lastPathComponent
      }
      destination = directory.appendingPathComponent(url.deletingPathExtension().lastPathComponent + " \(suffix).mov")
      suffix += 1
    }
    try fs.copyItem(at: url, to: destination)
    return destination.lastPathComponent
  }
}

@_cdecl("animation_screen_aspect")
func animationScreenAspect(_ cursor: Bool) -> Double {
  precondition(Thread.isMainThread)
  let screens = NSScreen.screens
  let target = cursor ? screens.first { $0.frame.contains(NSEvent.mouseLocation) } : nil
  guard let area = (target ?? screens.first)?.visibleFrame, area.height > 0 else { return 16.0 / 9 }
  return area.width / area.height
}

// Sample a bounded, silent loop on the settings worker. The actual overlay stays in the parent.
@_cdecl("animation_frames")
func animationFrames(_ id: UnsafePointer<CChar>, _ poster: Bool, _ context: UnsafeMutableRawPointer,
                     _ receive: @convention(c) (UnsafeMutableRawPointer, UnsafeRawPointer, Int, Int) -> Bool) -> Double {
  guard let url = AnimationLibrary.resolve(String(cString: id)) else { return 0 }
  let movie = AnimationLibrary.asset(url)
  guard let duration = try? AnimationLibrary.onWorker({ try await movie.load(.duration).seconds }) else { return 0 }
  guard duration > 0, duration <= AnimationLibrary.maxDuration else { return 0 }
  let frames = poster ? 1 : min(48, max(1, Int(ceil(duration * 12))))
  let generator = AVAssetImageGenerator(asset: movie)
  generator.appliesPreferredTrackTransform = true
  generator.maximumSize = poster ? CGSize(width: 128, height: 96) : CGSize(width: 224, height: 224)
  generator.requestedTimeToleranceBefore = CMTime(value: 1, timescale: 24)
  generator.requestedTimeToleranceAfter = generator.requestedTimeToleranceBefore
  let format = CGBitmapInfo.byteOrder32Little.rawValue | CGImageAlphaInfo.premultipliedFirst.rawValue
  for i in 0..<frames {
    let keepGoing = autoreleasepool { () -> Bool in
      let time = CMTime(seconds: duration * (Double(i) + 0.5) / Double(frames), preferredTimescale: 600)
      guard let frame = try? AnimationLibrary.onWorker({ try await generator.image(at: time).image }) else { return true }
      guard let bitmap = CGContext(data: nil, width: frame.width, height: frame.height,
        bitsPerComponent: 8, bytesPerRow: frame.width * 4, space: CGColorSpaceCreateDeviceRGB(),
        bitmapInfo: format), let pixels = bitmap.data else { return false }
      bitmap.setBlendMode(.copy)
      bitmap.draw(frame, in: CGRect(x: 0, y: 0, width: frame.width, height: frame.height))
      return withExtendedLifetime(bitmap) { receive(context, pixels, frame.width, frame.height) }
    }
    if !keepGoing { return 0 }
  }
  return duration
}

private let imports = DispatchQueue(label: "net.zouri.snotice.animation-import", qos: .userInitiated)

@_cdecl("animation_import")
func animationImport(_ replacement: UnsafePointer<CChar>?, _ context: UnsafeMutableRawPointer,
                     _ reply: @escaping @convention(c) (UnsafeMutableRawPointer, Bool, UnsafePointer<CChar>?) -> Void) {
  precondition(Thread.isMainThread)
  guard let window = NSApp.keyWindow else { reply(context, false, nil); return }
  let picker = NSOpenPanel()
  let file = replacement.map { String(cString: $0) }
  picker.allowedContentTypes = [.quickTimeMovie]
  picker.prompt = file == nil ? "导入" : "替换"
  picker.message = "选择透明 MOV（HEVC Alpha 或 ProRes 4444，最多 30 秒、200 MB），视频将复制到 SNotice 动画库"
  picker.beginSheetModal(for: window) { result in
    guard result == .OK, let url = picker.url else { reply(context, false, nil); return }
    let token = UInt(bitPattern: context)
    imports.async {
      let context = UnsafeMutableRawPointer(bitPattern: token)!
      do {
        let name = try AnimationLibrary.onWorker { try await AnimationLibrary.importFile(url, replacing: file) }
        name.withCString { reply(context, true, $0) }
      } catch {
        error.localizedDescription.withCString { reply(context, false, $0) }
      }
    }
  }
}
