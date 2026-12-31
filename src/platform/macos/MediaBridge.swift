import AppKit
import AVFoundation
import UniformTypeIdentifiers

@_cdecl("snotice_media_request")
func mediaRequest(_ bytes: UnsafePointer<CChar>) -> UnsafeMutablePointer<CChar>? {
  func reply(_ object: [String: Any]) -> UnsafeMutablePointer<CChar>? {
    guard let data = try? JSONSerialization.data(withJSONObject: object) else { return nil }
    return strdup(String(decoding: data, as: UTF8.self))
  }
  guard let args = try? JSONSerialization.jsonObject(with: Data(String(cString: bytes).utf8)) as? [Any],
        let op = args.first as? String else { return nil }
  do {
    if op == "animation-files" {
      let files = AnimationLibrary.files()
      return reply(["value": ["custom": files]])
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
    if op == "animation-reveal" {
      guard args.count >= 2, let file = args[1] as? String,
            let url = AnimationLibrary.resolve("custom:" + file) else {
        return reply(["error": "自定义动画不存在"])
      }
      NSWorkspace.shared.activateFileViewerSelecting([url])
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
    return nil
  } catch { return reply(["error": error.localizedDescription]) }
}

@_cdecl("snotice_media_release")
func mediaRelease(_ bytes: UnsafeMutablePointer<CChar>) { free(bytes) }

@_cdecl("snotice_pick_sound")
func pickSound(_ context: UnsafeMutableRawPointer,
                 _ reply: @escaping @convention(c) (UnsafeMutableRawPointer, Bool, UnsafePointer<CChar>?) -> Void) {
  guard let window = NSApp.keyWindow else { reply(context, false, nil); return }
  let picker = NSOpenPanel()
  picker.allowedContentTypes = [.audio]
  picker.prompt = "导入"
  picker.message = "选择提示音（不超过 20 MB），音频将复制到 SNotice 音效库"
  picker.beginSheetModal(for: window) { result in
    guard result == .OK, let url = picker.url else { reply(context, false, nil); return }
    url.path.withCString { reply(context, true, $0) }
  }
}
