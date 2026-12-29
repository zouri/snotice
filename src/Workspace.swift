import AppKit
import AVFoundation
import UniformTypeIdentifiers
import WebKit

typealias Request = @convention(c) (UnsafePointer<CChar>) -> UnsafeMutablePointer<CChar>?
typealias Release = @convention(c) (UnsafeMutablePointer<CChar>) -> Void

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
  static func displayName(_ file: String) -> String {
    var bytes = [UInt8](repeating: 0, count: 1024)
    let size = getxattr(custom.appendingPathComponent(file).path, nameKey, &bytes, 1024, 0, XATTR_NOFOLLOW)
    return size > 0 ? String(decoding: bytes.prefix(size), as: UTF8.self) : file
  }

  static func rename(_ file: String, to name: String) throws {
    let files = files(in: custom)
    let label = name.trimmingCharacters(in: .whitespacesAndNewlines)
    guard files.contains(file), !label.isEmpty, label.utf8.count <= 1024,
          !label.contains("/"), !label.contains(where: { $0.isNewline }) else {
      throw NSError(domain: "SNotice", code: 3, userInfo: [NSLocalizedDescriptionKey: "提示音名称无效"])
    }
    guard !files.contains(where: { $0 != file && displayName($0).caseInsensitiveCompare(label) == .orderedSame }) else {
      throw NSError(domain: "SNotice", code: 4, userInfo: [NSLocalizedDescriptionKey: "已有同名提示音"])
    }
    let result = label.withCString {
      setxattr(custom.appendingPathComponent(file).path, nameKey, $0, label.utf8.count, 0, XATTR_NOFOLLOW)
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

// Only the compiled-in document is allowed to use the private panel bridge.
private final class Workspace: NSObject, WKUIDelegate, WKNavigationDelegate, WKScriptMessageHandlerWithReply {
  static let shared = Workspace()
  private var view: WKWebView?
  private var request: Request?
  private var release: Release?
  private var keyMonitor: Any?
  private let waveformQueue = DispatchQueue(label: "net.zouri.snotice.waveform", qos: .userInitiated)

  func userContentController(_ userContentController: WKUserContentController,
                             didReceive message: WKScriptMessage,
                             replyHandler: @escaping (Any?, String?) -> Void) {
    guard message.frameInfo.isMainFrame, let file = message.body as? String else {
      replyHandler(nil, "无效的提示音")
      return
    }
    waveformQueue.async {
      let peaks = try? SoundLibrary.waveform(file)
      DispatchQueue.main.async {
        replyHandler(peaks, peaks == nil ? "无法读取波形" : nil)
      }
    }
  }

  func open(_ html: String, index: Int32, request: @escaping Request, release: @escaping Release) {
    self.request = request
    self.release = release
    guard let container = NSApp.windows.first(where: { $0.title == "SNotice" })?.contentView else {
      NSLog("SNotice window unavailable")
      return
    }
    if let view {
      view.evaluateJavaScript("reloadWorkspace(\(index))")
      view.window?.makeFirstResponder(view)
      return
    }
    let configuration = WKWebViewConfiguration()
    configuration.userContentController.addScriptMessageHandler(self, contentWorld: .page, name: "waveform")
    configuration.websiteDataStore = .nonPersistent()
    let web = WKWebView(frame: container.bounds, configuration: configuration)
    web.autoresizingMask = [.width, .height]
    web.uiDelegate = self
    web.navigationDelegate = self
    container.addSubview(web)
    self.view = web
    // Handle window commands before the focused WebKit control consumes them.
    keyMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak web] event in
      guard let window = web?.window, window.isKeyWindow,
            event.modifierFlags.intersection([.command, .control, .option, .shift]) == .command
      else { return event }
      switch event.charactersIgnoringModifiers?.lowercased() {
      case "w":
        if !event.isARepeat { window.performClose(nil) }
      case "q":
        if !event.isARepeat, let reply = #"["quit"]"#.withCString({ request($0) }) {
          release(reply)
        }
      default:
        return event
      }
      return nil
    }
    web.loadHTMLString(html.replacingOccurrences(of: "__INITIAL_PAGE__", with: String(index)), baseURL: nil)
    container.window?.makeFirstResponder(web)
  }

  func refresh() {
    guard let view else { return }
    view.evaluateJavaScript("window.refreshStatus?.()")
  }

  func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
               decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
    decisionHandler(action.targetFrame?.isMainFrame == true && action.request.url?.absoluteString == "about:blank" ? .allow : .cancel)
  }

  func webView(_ webView: WKWebView, runJavaScriptTextInputPanelWithPrompt prompt: String,
               defaultText: String?, initiatedByFrame frame: WKFrameInfo,
               completionHandler: @escaping (String?) -> Void) {
    guard frame.isMainFrame, prompt == "snotice", let text = defaultText,
          let request, let release else { completionHandler(nil); return }
    if let message = try? JSONSerialization.jsonObject(with: Data(text.utf8)) as? [Any],
       let op = message.first as? String {
      if ["sounds", "import-sound", "rename-sound", "delete-sound", "trim-sound"].contains(op) {
        func reply(_ object: [String: Any]) {
          let data = try? JSONSerialization.data(withJSONObject: object)
          completionHandler(data.map { String(decoding: $0, as: UTF8.self) })
        }
        if op == "sounds" {
          let files = SoundLibrary.files(in: SoundLibrary.custom)
          var library: [String: Any] = [
            "system": SoundLibrary.files(in: SoundLibrary.system),
            "custom": files,
            "names": Dictionary(uniqueKeysWithValues: files.map { ($0, SoundLibrary.displayName($0)) })
          ]
          if message.count > 1, message[1] as? Bool == true {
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
          reply(["value": library])
          return
        }
        if op != "import-sound" {
          guard message.count == (op == "delete-sound" ? 2 : 3), let file = message[1] as? String,
                SoundLibrary.files(in: SoundLibrary.custom).contains(file) else {
            reply(["error": "自定义提示音不存在"])
            return
          }
          do {
            if op == "trim-sound" {
              try SoundLibrary.saveClip(file, times: message[2] as? [Double] ?? [])
            } else if op == "rename-sound" {
              try SoundLibrary.rename(file, to: message.last as? String ?? "")
            } else {
              guard let response = #"["config"]"#.withCString({ request($0) }) else {
                reply(["error": "无法检查触发器引用"])
                return
              }
              defer { release(response) }
              let object = try JSONSerialization.jsonObject(with: Data(String(cString: response).utf8))
              guard let result = object as? [String: Any], let config = result["value"] as? [String: Any],
                    let hooks = config["hooks"] as? [[String: Any]] else {
                reply(["error": "无法检查触发器引用"])
                return
              }
              if hooks.contains(where: { ($0["cfg"] as? [String: Any])?["tone"] as? String == "custom:" + file }) {
                reply(["error": "提示音仍被触发器使用，请先更换提示音并保存"])
                return
              }
              try FileManager.default.trashItem(at: SoundLibrary.custom.appendingPathComponent(file),
                                                resultingItemURL: nil)
            }
            reply(["value": true])
          } catch { reply(["error": error.localizedDescription]) }
          return
        }
        guard let window = webView.window else { completionHandler(nil); return }
        let picker = NSOpenPanel()
        picker.allowedContentTypes = [.audio]
        picker.prompt = "导入"
        picker.message = "选择提示音（不超过 20 MB），音频将复制到 SNotice 音效库"
        picker.beginSheetModal(for: window) { result in
          guard result == .OK, let url = picker.url else { reply(["value": NSNull()]); return }
          do { reply(["value": try SoundLibrary.importFile(url)]) }
          catch { reply(["error": error.localizedDescription]) }
        }
        return
      }
      if op == "fonts" {
        let manager = NSFontManager.shared
        let families = manager.availableFontFamilies.map { family in
          [family, manager.localizedName(forFamily: family, face: nil)]
        }.sorted { $0[1].localizedStandardCompare($1[1]) == .orderedAscending }
        let data = try? JSONSerialization.data(withJSONObject: ["value": families])
        completionHandler(data.map { String(decoding: $0, as: UTF8.self) })
        return
      }
      if op == "copy", message.count == 2, let value = message[1] as? String {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(value, forType: .string)
        completionHandler("{}")
        return
      }
    }
    guard let response = text.withCString({ request($0) }) else { completionHandler(nil); return }
    defer { release(response) }
    completionHandler(String(cString: response))
  }

  func webView(_ webView: WKWebView, runJavaScriptConfirmPanelWithMessage message: String,
               initiatedByFrame frame: WKFrameInfo, completionHandler: @escaping (Bool) -> Void) {
    guard let window = webView.window else { completionHandler(false); return }
    let alert = NSAlert()
    alert.messageText = message
    alert.addButton(withTitle: "取消")
    alert.addButton(withTitle: "确认")
    alert.beginSheetModal(for: window) { completionHandler($0 == .alertSecondButtonReturn) }
  }
}

@_cdecl("workspace_open")
func workspaceOpen(_ bytes: UnsafePointer<UInt8>, _ length: Int, _ index: Int32,
                   _ request: @escaping Request, _ release: @escaping Release) {
  let page = String(decoding: UnsafeBufferPointer(start: bytes, count: length), as: UTF8.self)
  DispatchQueue.main.async {
    Workspace.shared.open(page, index: index, request: request, release: release)
  }
}

@_cdecl("workspace_refresh")
func workspaceRefresh() {
  DispatchQueue.main.async { Workspace.shared.refresh() }
}
