import AppKit
import AVFoundation
import UniformTypeIdentifiers

enum SoundLibrary {
  static let system = URL(fileURLWithPath: "/System/Library/Sounds", isDirectory: true)
  static let custom = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
    .appendingPathComponent("net.zouri.snotice/Sounds", isDirectory: true)

  static func files(in directory: URL) -> [String] {
    let urls = try? FileManager.default.contentsOfDirectory(at: directory,
      includingPropertiesForKeys: [.isRegularFileKey], options: .skipsHiddenFiles)
    return (urls ?? []).filter {
      UTType(filenameExtension: $0.pathExtension)?.conforms(to: .audio) == true &&
        (try? $0.resourceValues(forKeys: [.isRegularFileKey]).isRegularFile) == true
    }.map(\.lastPathComponent).sorted { $0.localizedStandardCompare($1) == .orderedAscending }
  }

  static func load(_ id: String) -> NSSound? {
    let parts = id.split(separator: ":", maxSplits: 1)
    guard parts.count == 2, ["system", "custom"].contains(parts[0]),
          !parts[1].contains("/"), !parts[1].hasPrefix(".") else { return nil }
    let directory = parts[0] == "system" ? system : custom
    let url = directory.appendingPathComponent(String(parts[1]))
    guard (try? url.resourceValues(forKeys: [.isRegularFileKey]).isRegularFile) == true else { return nil }
    return NSSound(contentsOf: url, byReference: true)
  }

  // Decode in bounded chunks, retaining only the loudest sample in each time bin.
  static func waveform(_ file: String) throws -> [Float] {
    guard files(in: custom).contains(file) else { throw CocoaError(.fileNoSuchFile) }
    let audio = try AVAudioFile(forReading: custom.appendingPathComponent(file),
                                commonFormat: .pcmFormatFloat32, interleaved: false)
    let frames = audio.length
    guard frames > 0, let buffer = AVAudioPCMBuffer(pcmFormat: audio.processingFormat, frameCapacity: 16384),
          let channels = buffer.floatChannelData else { throw CocoaError(.fileReadCorruptFile) }
    let channelCount = Int(audio.processingFormat.channelCount)
    // Preserve 512 bins per visible window even at 32x zoom.
    let binCount = min(frames, 512 * 32)
    var peaks = [Float](repeating: 0, count: Int(binCount))
    var offset: Int64 = 0
    while offset < frames {
      try audio.read(into: buffer)
      if buffer.frameLength == 0 { break }
      for i in 0..<Int(buffer.frameLength) {
        let bin = Int(min(binCount - 1, (offset + Int64(i)) * binCount / frames))
        for channel in 0..<channelCount {
          let sample = abs(channels[channel][i])
          if sample.isFinite { peaks[bin] = max(peaks[bin], sample) }
        }
      }
      offset += Int64(buffer.frameLength)
    }
    return peaks
  }

  // The filename is a stable trigger ID. Keep the user-facing name on the imported copy.
  private static let nameKey = "net.zouri.snotice.displayName"
  private static let clipKey = "net.zouri.snotice.clip"

  static func clip(_ file: String, duration: Double) -> [Double]? {
    var bytes = [UInt8](repeating: 0, count: 128)
    let size = getxattr(custom.appendingPathComponent(file).path, clipKey, &bytes, 128, 0, XATTR_NOFOLLOW)
    guard size > 0, let times = try? JSONDecoder().decode([Double].self, from: Data(bytes.prefix(size))),
          times.count == 2, times[0] >= 0, times[0] < times[1], times[1] <= duration else { return nil }
    return times
  }

  static func saveClip(_ file: String, times: [Double]) throws {
    guard let sound = load("custom:" + file), times.count == 2,
          times[0] >= 0, times[0] < times[1], times[1] <= sound.duration else {
      throw NSError(domain: "SNotice", code: 5, userInfo: [NSLocalizedDescriptionKey: "请检查裁剪起止时间"])
    }
    let path = custom.appendingPathComponent(file).path
    if times == [0, sound.duration] {
      if removexattr(path, clipKey, XATTR_NOFOLLOW) != 0 && errno != ENOATTR {
        throw NSError(domain: NSPOSIXErrorDomain, code: Int(errno))
      }
      return
    }
    let data = try JSONEncoder().encode(times)
    let result = data.withUnsafeBytes { setxattr(path, clipKey, $0.baseAddress, data.count, 0, XATTR_NOFOLLOW) }
    if result != 0 { throw NSError(domain: NSPOSIXErrorDomain, code: Int(errno)) }
  }
  static func displayName(_ file: String, in directory: URL = custom) -> String {
    var bytes = [UInt8](repeating: 0, count: 1024)
    let size = getxattr(directory.appendingPathComponent(file).path, nameKey, &bytes, 1024, 0, XATTR_NOFOLLOW)
    return size > 0 ? String(decoding: bytes.prefix(size), as: UTF8.self) : file
  }

  static func rename(_ file: String, to name: String, in directory: URL = custom) throws {
    let files = directory == custom ? files(in: custom) : AnimationLibrary.files()
    let label = name.trimmingCharacters(in: .whitespacesAndNewlines)
    guard files.contains(file), !label.isEmpty, label.utf8.count <= 1024,
          !label.contains("/"), !label.contains(where: { $0.isNewline }) else {
      throw NSError(domain: "SNotice", code: 3, userInfo: [NSLocalizedDescriptionKey: "素材名称无效"])
    }
    guard !files.contains(where: { $0 != file && displayName($0, in: directory).caseInsensitiveCompare(label) == .orderedSame }) else {
      throw NSError(domain: "SNotice", code: 4, userInfo: [NSLocalizedDescriptionKey: "已有同名素材"])
    }
    let result = label.withCString {
      setxattr(directory.appendingPathComponent(file).path, nameKey, $0, label.utf8.count, 0, XATTR_NOFOLLOW)
    }
    if result != 0 { throw NSError(domain: NSPOSIXErrorDomain, code: Int(errno)) }
  }

  static func importFile(_ url: URL) throws -> String {
    let info = try url.resourceValues(forKeys: [.fileSizeKey, .isRegularFileKey])
    guard info.isRegularFile == true, let size = info.fileSize, size <= 20 * 1024 * 1024 else {
      throw NSError(domain: "SNotice", code: 1, userInfo: [NSLocalizedDescriptionKey: "请选择不超过 20 MB 的音频文件"])
    }
    guard !url.lastPathComponent.hasPrefix("."),
          UTType(filenameExtension: url.pathExtension)?.conforms(to: .audio) == true,
          let sound = NSSound(contentsOf: url, byReference: false), sound.duration > 0 else {
      throw NSError(domain: "SNotice", code: 2, userInfo: [NSLocalizedDescriptionKey: "无法播放此音频文件"])
    }
    let fs = FileManager.default
    try fs.createDirectory(at: custom, withIntermediateDirectories: true)
    var destination = custom.appendingPathComponent(url.lastPathComponent)
    var suffix = 2
    while fs.fileExists(atPath: destination.path) {
      if fs.contentsEqual(atPath: url.path, andPath: destination.path) { return destination.lastPathComponent }
      destination = custom.appendingPathComponent(url.deletingPathExtension().lastPathComponent + " \(suffix)")
        .appendingPathExtension(url.pathExtension)
      suffix += 1
    }
    try fs.copyItem(at: url, to: destination)
    return destination.lastPathComponent
  }
}


@_cdecl("sound_request")
func soundRequest(_ bytes: UnsafePointer<CChar>) -> UnsafeMutablePointer<CChar>? {
  func reply(_ object: [String: Any]) -> UnsafeMutablePointer<CChar>? {
    guard let data = try? JSONSerialization.data(withJSONObject: object) else { return nil }
    return strdup(String(decoding: data, as: UTF8.self))
  }
  guard let args = try? JSONSerialization.jsonObject(with: Data(String(cString: bytes).utf8)) as? [Any],
        let op = args.first as? String else { return nil }
  do {
    if op == "animation-files" {
      let files = AnimationLibrary.files()
      let names = Dictionary(uniqueKeysWithValues: files.map { ($0, SoundLibrary.displayName($0, in: AnimationLibrary.custom)) })
      return reply(["value": ["custom": files, "names": names] as [String: Any]])
    }
    if op == "animation-info", let id = args.last as? String, let url = AnimationLibrary.resolve(id) {
      let movie = AnimationLibrary.asset(url)
      let (duration, size) = try AnimationLibrary.onWorker {
        let duration = try await movie.load(.duration).seconds
        guard duration.isFinite, let video = try await movie.loadTracks(withMediaType: .video).first else {
          throw NSError(domain: "SNotice", code: 6, userInfo: [NSLocalizedDescriptionKey: "无法读取动画"])
        }
        let (size, transform) = try await video.load(.naturalSize, .preferredTransform)
        return (duration, size.applying(transform))
      }
      let bytes = try url.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0
      let info = String(format: "%.1f 秒 · %.0f × %.0f · %@", duration, abs(size.width),
                        abs(size.height), ByteCountFormatter.string(fromByteCount: Int64(bytes), countStyle: .file))
      return reply(["value": info])
    }
    if op == "animation-rename" || op == "animation-delete" || op == "animation-reveal" {
      guard args.count >= 2, let file = args[1] as? String,
            let url = AnimationLibrary.resolve("custom:" + file) else {
        return reply(["error": "自定义动画不存在"])
      }
      if op == "animation-rename" {
        try SoundLibrary.rename(file, to: args.last as? String ?? "", in: AnimationLibrary.custom)
      } else if op == "animation-delete" {
        try FileManager.default.trashItem(at: url, resultingItemURL: nil)
      } else {
        NSWorkspace.shared.activateFileViewerSelecting([url])
      }
      return reply(["value": true])
    }
    if op == "animation-credits" {
      let url = AnimationLibrary.builtins.appendingPathComponent("CREDITS.txt")
      guard NSWorkspace.shared.open(url) else { return reply(["error": "无法打开动画素材授权说明"]) }
      return reply(["value": true])
    }
    if op == "fonts" {
      let manager = NSFontManager.shared
      return reply(["value": manager.availableFontFamilies.map { family in
        [family, manager.localizedName(forFamily: family, face: nil)]
      }.sorted { $0[1].localizedStandardCompare($1[1]) == .orderedAscending }])
    }
    let files = SoundLibrary.files(in: SoundLibrary.custom)
    if op == "list" {
      var library: [String: Any] = [
        "system": SoundLibrary.files(in: SoundLibrary.system),
        "custom": files, "names": Dictionary(uniqueKeysWithValues: files.map { ($0, SoundLibrary.displayName($0)) })
      ]
      if args.count > 1, args[1] as? Bool == true {
        var durations = [String: Double]()
        var clips = [String: [Double]]()
        for file in files {
          if let seconds = SoundLibrary.load("custom:" + file)?.duration, seconds.isFinite, seconds > 0 {
            durations[file] = seconds
            clips[file] = SoundLibrary.clip(file, duration: seconds)
          }
        }
        library["durations"] = durations
        library["clips"] = clips
      }
      return reply(["value": library])
    }
    guard args.count >= 2, let file = args[1] as? String, files.contains(file) else {
      return reply(["error": "自定义提示音不存在"])
    }
    switch op {
    case "reveal": NSWorkspace.shared.activateFileViewerSelecting([SoundLibrary.custom.appendingPathComponent(file)])
    case "waveform": return reply(["value": try SoundLibrary.waveform(file)])
    case "trim": try SoundLibrary.saveClip(file, times: args.last as? [Double] ?? [])
    case "rename": try SoundLibrary.rename(file, to: args.last as? String ?? "")
    case "delete": try FileManager.default.trashItem(at: SoundLibrary.custom.appendingPathComponent(file),
                                                     resultingItemURL: nil)
    default: return nil
    }
    return reply(["value": true])
  } catch { return reply(["error": error.localizedDescription]) }
}

@_cdecl("sound_release")
func soundRelease(_ bytes: UnsafeMutablePointer<CChar>) { free(bytes) }

@_cdecl("sound_import")
func soundImport(_ context: UnsafeMutableRawPointer,
                 _ reply: @escaping @convention(c) (UnsafeMutableRawPointer, Bool, UnsafePointer<CChar>?) -> Void) {
  guard let window = NSApp.keyWindow else { reply(context, false, nil); return }
  let picker = NSOpenPanel()
  picker.allowedContentTypes = [.audio]
  picker.prompt = "导入"
  picker.message = "选择提示音（不超过 20 MB），音频将复制到 SNotice 音效库"
  picker.beginSheetModal(for: window) { result in
    guard result == .OK, let url = picker.url else { reply(context, false, nil); return }
    do {
      try SoundLibrary.importFile(url).withCString { reply(context, true, $0) }
    } catch {
      error.localizedDescription.withCString { reply(context, false, $0) }
    }
  }
}
