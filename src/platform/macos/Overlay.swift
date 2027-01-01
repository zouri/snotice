import AppKit
import AVFoundation
import ServiceManagement

@_cdecl("login_item")
public func loginItem(_ change: Int32) -> Int32 {
  let item = SMAppService.mainApp
  do {
    if change == 1 { try item.register() }
    if change == 0 { try item.unregister() }
    switch item.status {
    case .enabled: return 1
    case .requiresApproval: return 2
    case .notRegistered: return 0
    case .notFound: return 3
    default: return -1
    }
  } catch {
    NSLog("Login item: %@", error.localizedDescription)
    return -2
  }
}
import QuartzCore
import UserNotifications

private struct Notice: Decodable {
  let activateCodex: Bool?
  let terminalSourcePid: Int32?
  let terminalPreciseJump: Bool?
  let title, message, category: String
  let flashColor, barrageColor, barrageLane: String?
  let barrageBackground: String?
  let fontFamily, fontWeight: String?
  let strokeColor: String?
  let strokeWidth: Double?
  let backgroundOpacity: Double?
  let flashDuration, edgeRepeat, barrageDuration, barrageRepeat: Int?
  let edgeWidth, edgeOpacity, barrageSpeed, barrageFontSize: Double?
  let edgeSpeed, edgeTrail: Double?
  let edgeStyle, display: String?
  let animation, animationPosition: String?
  let animationX, animationY: Double?
  let animationSize, animationSpeed, animationOpacity, animationInterval: Double?
  let animationRepeat: Int?
  let showSound: Bool
  let soundName: String?
  let soundVolume, barrageOpacity: Double?
  let fillOpacity, fillFrequency, laneFraction, travelSeconds, dismissSeconds: Double?

  func playSound() {
    guard let name = soundName, name != "Default" else { NSSound.beep(); return }
    guard let sound = NSSound(named: NSSound.Name(name)) else { return }
    sound.stop()
    sound.volume = Float(soundVolume ?? 0.75)
    sound.play()
  }
}

@_cdecl("setup_notifications")
func setupNotifications() {
  if Bundle.main.bundleIdentifier != nil {
    UNUserNotificationCenter.current().delegate = Notifications.shared
  }
}

@_cdecl("source_active")
func sourceActive(_ host: UnsafePointer<CChar>) -> Int32 {
  NSWorkspace.shared.frontmostApplication?.bundleIdentifier?.lowercased() == String(cString: host) ? 1 : 0
}

private final class Notifications: NSObject, UNUserNotificationCenterDelegate {
  static let shared = Notifications()
  private var terminals: [String: TerminalTarget] = [:]
  // Opt-in packaged app diagnostics. Never log titles, bodies or hook payloads.
  private static let tracing = ProcessInfo.processInfo.environment["SNOTICE_TEST_NATIVE"] == "1"

  func userNotificationCenter(_ center: UNUserNotificationCenter,
    didReceive response: UNNotificationResponse,
    withCompletionHandler completionHandler: @escaping () -> Void) {
    guard response.actionIdentifier == UNNotificationDefaultActionIdentifier
    else { completionHandler(); return }
    let jump = response.notification.request.content.userInfo["activateCodex"] as? Bool == true
    if Self.tracing { NSLog("SNotice: clicked, activateCodex=\(jump)") }
    guard jump else {
      let key = response.notification.request.identifier
      DispatchQueue.main.async {
        self.terminals.removeValue(forKey: key)?.activate(trace: Self.tracing)
        completionHandler()
      }
      return
    }
    DispatchQueue.main.async {
      let workspace = NSWorkspace.shared
      guard let app = workspace.urlForApplication(withBundleIdentifier: "com.openai.codex") else {
        NSLog("SNotice: Codex app unavailable")
        completionHandler()
        return
      }
      let options = NSWorkspace.OpenConfiguration()
      options.activates = true
      workspace.openApplication(at: app, configuration: options) { running, error in
        if Self.tracing {
          DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) {
            NSLog("SNotice: Codex active=\(running?.isActive == true)")
          }
        }
        if let error { NSLog("SNotice: Codex open failed (%ld)", (error as NSError).code) }
        completionHandler()
      }
    }
  }

  func userNotificationCenter(_ center: UNUserNotificationCenter,
    willPresent notification: UNNotification,
    withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void) {
    completionHandler([.banner, .list, .sound])
  }

  func send(_ n: Notice, payload: [String: Any], finish: @escaping (Int32) -> Void) {
    guard Bundle.main.bundleIdentifier != nil else { finish(500); return }
    let center = UNUserNotificationCenter.current()
    center.delegate = self
    let deadline = DispatchTime.now() + 44
    let identifier = UUID().uuidString
    if let pid = n.terminalSourcePid {
      let target = TerminalTarget.resolve(pid, precise: n.terminalPreciseJump == true, trace: Self.tracing)
      if Self.tracing { NSLog("SNotice: terminal resolved=\(target != nil)") }
      terminals[identifier] = target
      DispatchQueue.main.asyncAfter(deadline: deadline + 12) {
        self.terminals.removeValue(forKey: identifier)
      }
    }
    let submit = {
      guard DispatchTime.now() < deadline else { finish(500); return }
      let content = UNMutableNotificationContent()
      content.title = n.title
      content.body = n.message
      if n.showSound && n.soundName == "Default" { content.sound = .default }
      if !payload.isEmpty, let data = try? JSONSerialization.data(withJSONObject: payload) {
        content.userInfo = ["payload": String(decoding: data, as: UTF8.self)]
      }
      if n.activateCodex == true { content.userInfo["activateCodex"] = true }
      let request = UNNotificationRequest(identifier: identifier, content: content, trigger: nil)
      center.add(request) { error in
        if error == nil, let seconds = n.dismissSeconds {
          DispatchQueue.main.asyncAfter(deadline: .now() + seconds) {
            center.removeDeliveredNotifications(withIdentifiers: [request.identifier])
          }
        }
        if let error { NSLog("Notification: %@", error.localizedDescription) }
        if error == nil && n.showSound && n.soundName != "Default" {
          center.getNotificationSettings { current in
            if current.soundSetting == .enabled { DispatchQueue.main.async { n.playSound() } }
          }
        }
        finish(error == nil ? 200 : Self.failureCode(error))
      }
    }
    center.getNotificationSettings { settings in
      if Self.tracing {
        NSLog("SNotice: authorized=\(settings.authorizationStatus == .authorized) alerts=\(settings.alertSetting == .enabled) center=\(settings.notificationCenterSetting == .enabled)")
      }
      switch settings.authorizationStatus {
      case .denied: finish(403)
      case .notDetermined:
        center.requestAuthorization(options: [.alert, .sound]) { granted, error in
          if let error { finish(Self.failureCode(error)); return }
          if granted { submit() } else { finish(403) }
        }
      default: submit()
      }
    }
  }

  private static func failureCode(_ error: Error?) -> Int32 {
    guard let reason = error as? UNError else { return 500 }
    return reason.code == .notificationsNotAllowed ? 403 : 500
  }
}

@_cdecl("deliver")
public func deliver(_ bytes: UnsafePointer<UInt8>, _ length: Int, _ context: UInt,
                    _ reply: @escaping @convention(c) (UInt, Int32) -> Void) {
  let data = Data(bytes: bytes, count: length)
  DispatchQueue.main.async {
    guard let n = try? JSONDecoder().decode(Notice.self, from: data) else { reply(context, 500); return }
    if n.category.isEmpty {
      let raw = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
      Notifications.shared.send(n, payload: raw?["payload"] as? [String: Any] ?? [:]) { reply(context, $0) }
      return
    }
    guard let kind = OverlayKind(rawValue: n.category) else { reply(context, 400); return }
    let seconds = kind.duration(flash: n.flashDuration, barrage: n.barrageDuration)
    let ok = NativeOverlay.shared.show(kind, seconds, notice: n)
    reply(context, ok ? 200 : 500)
  }
}

func reduceMotion() -> Int32 {
  NSWorkspace.shared.accessibilityDisplayShouldReduceMotion ? 1 : 0
}

@_cdecl("stop_effects")
func stopEffects() {
  DispatchQueue.main.async {
    NativeOverlay.shared.reset()
    for name in ["Glass", "Ping", "Pop"] { NSSound(named: NSSound.Name(name))?.stop() }
  }
}

enum OverlayKind: String {
  case full = "flash_full"
  case edge = "flash_edge"
  case barrage, animation

  var isFlash: Bool { self == .full || self == .edge }

  func duration(flash: Int?, barrage: Int?) -> Double {
    switch self {
    case .full, .edge: return min(300, Double(flash ?? 500) / 1000)
    case .barrage: return min(300, Double(barrage ?? 6000) / 1000)
    case .animation: return 4
    }
  }
}

struct ReducedOverlay {
  let frame: NSRect
  let lifetime: Double

  init(kind: OverlayKind, seconds: Double, screen: NSRect, visible: NSRect) {
    if kind.isFlash {
      frame = screen
      lifetime = min(5, max(1, seconds))
    } else {
      let width = min(480, max(1, visible.width - 32))
      let y = kind == .barrage ? visible.maxY - 100 : visible.minY + 20
      frame = NSRect(x: visible.midX - width / 2, y: y, width: width, height: 80)
      lifetime = min(8, max(4, seconds))
    }
  }
}

private final class NativeOverlay {
  static let shared = NativeOverlay()
  private var outputs = [OverlayKind: [ScreenOverlay]]()
  private init() {
    NotificationCenter.default.addObserver(forName: NSApplication.didChangeScreenParametersNotification,
      object: nil, queue: .main) { [weak self] _ in self?.reset() }
    NSWorkspace.shared.notificationCenter.addObserver(
      forName: NSWorkspace.accessibilityDisplayOptionsDidChangeNotification,
      object: nil, queue: .main) { [weak self] _ in
        if reduceMotion() != 0 { self?.reset() }
      }
  }

  func reset() {
    outputs.values.joined().forEach { $0.clear() }
    outputs.removeAll()
  }

  @discardableResult
  func show(_ kind: OverlayKind, _ seconds: Double, notice: Notice) -> Bool {
    let video = kind == .animation ? notice.animation.flatMap(AnimationLibrary.resolve) : nil
    if kind == .animation && video == nil { return false }
    // Replace only this channel; other effects from the same trigger stay visible.
    outputs.removeValue(forKey: kind)?.forEach { $0.clear() }
    let screens = NSScreen.screens
    guard let first = screens.first else { return false }
    let targets: [NSScreen]
    switch notice.display {
    case "all": targets = screens
    case "cursor": targets = [screens.first { $0.frame.contains(NSEvent.mouseLocation) } ?? first]
    default: targets = [first]
    }
    for screen in targets {
      let output = ScreenOverlay()
      outputs[kind, default: []].append(output)
      output.show(kind, seconds, screen, notice, video)
    }
    return true
  }
}

func animationFrame(in area: NSRect, video: CGSize, position: String, percent: CGFloat,
                    custom: CGPoint = CGPoint(x: 50, y: 50)) -> NSRect {
  let height = area.height * min(100, max(10, percent)) / 100
  let scale = min(height / video.height, area.width / video.width)
  let size = NSSize(width: max(1, round(video.width * scale)), height: max(1, round(video.height * scale)))
  let anchor: CGPoint
  switch position {
  case "bottomLeft": anchor = .zero
  case "bottomRight": anchor = CGPoint(x: 1, y: 0)
  case "center": anchor = CGPoint(x: 0.5, y: 0.5)
  case "custom":
    // The vertical slider runs top to bottom, opposite to AppKit's screen coordinates.
    anchor = CGPoint(x: min(100, max(0, custom.x)) / 100, y: (100 - min(100, max(0, custom.y))) / 100)
  default: anchor = CGPoint(x: 0.5, y: 0)
  }
  let x = area.minX + (area.width - size.width) * anchor.x
  let y = area.minY + (area.height - size.height) * anchor.y
  return NSRect(origin: NSPoint(x: round(x), y: round(y)), size: size)
}

private final class ScreenOverlay {
  private var panel: NSPanel?
  private var player: AVPlayer?
  private var playsRemaining = 0
  private var playerStatus: NSKeyValueObservation?
  private var videoSize: NSKeyValueObservation?
  private var playbackObservers = [NSObjectProtocol]()

  func clear() {
    guard let window = panel else { return }
    playerStatus = nil
    videoSize = nil
    playbackObservers.forEach { NotificationCenter.default.removeObserver($0) }
    playbackObservers.removeAll()
    player?.pause()
    player?.replaceCurrentItem(with: nil)
    player = nil
    window.orderOut(nil)
    window.contentView?.layer?.sublayers?.forEach { $0.removeAllAnimations() }
    window.contentView = nil
    window.close()
    panel = nil
  }

  func show(_ kind: OverlayKind, _ seconds: Double, _ screen: NSScreen, _ notice: Notice, _ video: URL?) {
    var frame = screen.frame
    var lifetime = seconds
    let reduced = reduceMotion() != 0
    let fontSize = max(1, min(180, notice.barrageFontSize ?? 30))
    let rows = min(8, max(1, notice.barrageRepeat ?? 1))
    let rowHeight = min(frame.height / CGFloat(rows), max(72, ceil(fontSize * 1.5) + 24))
    if reduced {
      let layout = ReducedOverlay(kind: kind, seconds: seconds, screen: frame, visible: screen.visibleFrame)
      frame = layout.frame
      lifetime = layout.lifetime
    } else if video != nil {
      // The final bounds depend on the movie's presentation size, available asynchronously.
      frame = NSRect(origin: screen.visibleFrame.origin, size: NSSize(width: 1, height: 1))
    } else if kind == .barrage {
      let height = rowHeight * CGFloat(rows)
      let offset: CGFloat
      switch notice.barrageLane {
      case "middle": offset = (frame.height - height) / 2
      case "bottom": offset = max(0, frame.height - height - 40)
      default: offset = min(frame.height - height, round(frame.height * (notice.laneFraction ?? 0.19)))
      }
      frame.origin.y = frame.maxY - offset - height
      frame.size.height = height
    }
    let window = NSPanel(
      contentRect: frame,
      styleMask: [.borderless, .nonactivatingPanel],
      backing: .buffered,
      defer: false
    )
    window.level = NSWindow.Level(rawValue: NSWindow.Level.statusBar.rawValue + 1)
    window.isOpaque = false
    window.isReleasedWhenClosed = false
    window.backgroundColor = .clear
    window.alphaValue = 1
    window.hasShadow = false
    window.ignoresMouseEvents = true
    window.collectionBehavior = [
      .canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle,
    ]
    window.setFrame(frame, display: false)
    let container = NSView(frame: NSRect(origin: .zero, size: frame.size))
    container.wantsLayer = true
    container.layer?.backgroundColor = NSColor.clear.cgColor
    window.contentView = container
    window.hidesOnDeactivate = false
    panel = window
    if reduced {
      // Keep the channel and its content without starting a player or a CA animation.
      if kind.isFlash {
        let border = CALayer()
        let inset: CGFloat = kind == .full ? 0 : 5
        border.frame = container.bounds.insetBy(dx: inset, dy: inset)
        border.borderColor = parseColor(notice.flashColor ?? "#19DFC0").cgColor
        border.borderWidth = 4
        border.opacity = 0.85
        container.layer?.addSublayer(border)
      } else {
        container.layer?.backgroundColor = NSColor(white: 0.1, alpha: 0.94).cgColor
        container.layer?.cornerRadius = 12
        let text = notice.message.isEmpty ? notice.title : notice.message
        let label = NSTextField(wrappingLabelWithString: text.isEmpty ? "SNotice" : text)
        label.font = .systemFont(ofSize: 17, weight: .medium)
        label.textColor = .white
        label.alignment = .center
        label.maximumNumberOfLines = 3
        label.lineBreakMode = .byTruncatingTail
        let width = max(1, frame.width - 32)
        let bounds = NSRect(x: 0, y: 0, width: width, height: 68)
        let height = min(68, ceil(label.cell?.cellSize(forBounds: bounds).height ?? 68))
        label.frame = NSRect(x: 16, y: (frame.height - height) / 2, width: width, height: height)
        container.addSubview(label)
      }
    } else if let video {
      let rate = Float(min(200, max(50, notice.animationSpeed ?? 100)) / 100)
      playsRemaining = min(10, max(1, notice.animationRepeat ?? 1))
      let interval = min(10, max(0, notice.animationInterval ?? 0))
      // The watchdog must allow every pass, including slow playback and seeks.
      lifetime = Double(playsRemaining) * (AnimationLibrary.maxDuration / Double(rate) + 5)
        + Double(playsRemaining - 1) * interval
      playAnimation(video, in: container, area: screen.visibleFrame, notice: notice, rate: rate, interval: interval)
    } else if kind == .full {
      let fill = CALayer()
      fill.frame = container.bounds
      fill.backgroundColor = parseColor(notice.flashColor ?? "red").cgColor
      fill.opacity = 0
      container.layer?.addSublayer(fill)
      let pulse = CAKeyframeAnimation(keyPath: "opacity")
      pulse.values = [0.0, notice.fillOpacity ?? 0.8, 0.0, 0.0]
      pulse.keyTimes = [0, 0.3, 0.85, 1]
      pulse.timingFunctions = Array(repeating: CAMediaTimingFunction(name: .easeInEaseOut), count: 3)
      if let hz = notice.fillFrequency {
        pulse.duration = 1 / min(2.5, max(0.5, hz))
      } else {
        // Direct notifications without a frequency still fit whole flashes.
        pulse.duration = seconds / max(1, (seconds * 1.5).rounded())
      }
      pulse.repeatDuration = seconds
      fill.add(pulse, forKey: "fullFlash")
    } else if kind == .edge {
      let geometry = buildEdgeGeometry(frame: container.bounds, lineWidth: max(2,min(48, notice.edgeWidth ?? 6)))
      let count = min(100, notice.edgeRepeat ?? 2)
      let duration = max(0.5, seconds)
      lifetime = min(300, duration * Double(count))
      // 100% is a two-second cycle.
      let cycle = notice.edgeSpeed.map { 200 / min(400, max(25, $0)) } ?? duration
      let cycles = Int(ceil(lifetime / cycle))
      // End even a partial cycle on Core Animation's clock, independent of main-queue cleanup.
      let edge = CALayer()
      edge.frame = container.bounds
      edge.opacity = 0
      let visible = CABasicAnimation(keyPath: "opacity")
      visible.fromValue = 1
      visible.toValue = 1
      visible.duration = lifetime
      edge.add(visible, forKey: "edgeLifetime")
      container.layer?.addSublayer(edge)
      applyEdgeStyle(style: EdgeLightingStyle(rawValue: notice.edgeStyle ?? "") ?? .sweep, rootLayer: edge,
        geometry: geometry, color: parseColor(notice.flashColor ?? "#19DFC0"),
        opacity: notice.edgeOpacity ?? 1, trailFraction: min(50, max(5, notice.edgeTrail ?? 20)) / 100,
        cycleSeconds: cycle, repeatCount: cycles)
    } else {
      // Direct notifications without separate background settings use whole-window opacity.
      if notice.backgroundOpacity == nil { window.alphaValue = notice.barrageOpacity ?? 1 }
      for row in 0..<rows {
        let rowLifetime = appendBarrage(in: container, seconds: seconds, notice: notice,
          fontSize: fontSize, offset: CGFloat(row) * rowHeight)
        lifetime = max(lifetime, rowLifetime)
      }
    }
    if reduced || video == nil { window.orderFrontRegardless() }
    DispatchQueue.main.asyncAfter(deadline: .now() + lifetime) { [weak self, weak window] in
      guard let self, let window, self.panel === window else { return }
      self.clear()
    }
  }

  private func playAnimation(_ url: URL, in container: NSView, area: NSRect, notice: Notice,
                             rate: Float, interval: Double) {
    let item = AVPlayerItem(asset: AnimationLibrary.asset(url))
    let playback = AVPlayer(playerItem: item)
    playback.isMuted = true
    player = playback
    let layer = AVPlayerLayer(player: playback)
    layer.opacity = Float(min(100, max(0, notice.animationOpacity ?? 100)) / 100)
    layer.frame = container.bounds
    layer.videoGravity = .resizeAspect
    layer.isOpaque = false
    layer.backgroundColor = NSColor.clear.cgColor
    container.layer?.addSublayer(layer)
    let position = notice.animationPosition ?? "bottomCenter"
    let custom = CGPoint(x: notice.animationX ?? 50, y: notice.animationY ?? 50)
    let percent = CGFloat(notice.animationSize ?? 42)
    videoSize = item.observe(\.presentationSize, options: [.initial, .new]) { [weak self] item, _ in
      let size = item.presentationSize
      guard size.width > 0, size.height > 0, size.width.isFinite, size.height.isFinite else { return }
      DispatchQueue.main.async { [weak self] in
        guard let window = self?.panel else { return }
        let frame = animationFrame(in: area, video: size, position: position, percent: percent, custom: custom)
        window.setFrame(frame, display: false)
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        layer.frame = CGRect(origin: .zero, size: frame.size)
        CATransaction.commit()
        if !window.isVisible { window.orderFrontRegardless() }
      }
    }
    let center = NotificationCenter.default
    playbackObservers.append(center.addObserver(forName: AVPlayerItem.failedToPlayToEndTimeNotification,
      object: item, queue: .main) { [weak self] _ in self?.clear() })
    playbackObservers.append(center.addObserver(forName: AVPlayerItem.didPlayToEndTimeNotification,
      object: item, queue: .main) { [weak self] _ in
      guard let self, let player = self.player else { return }
      self.playsRemaining -= 1
      guard self.playsRemaining > 0 else { self.clear(); return }
      // Rewind during the gap without displaying the last or first frame.
      let nextStart = DispatchTime.now() + interval
      if interval > 0 { self.panel?.alphaValue = 0 }
      player.seek(to: .zero, toleranceBefore: .zero, toleranceAfter: .zero) { [weak self, weak player] finished in
        DispatchQueue.main.asyncAfter(deadline: nextStart) { [weak self, weak player] in
          guard let self, let player, self.player === player else { return }
          guard finished else { self.clear(); return }
          self.panel?.alphaValue = 1
          player.rate = rate
        }
      }
    })
    playerStatus = item.observe(\.status, options: [.initial, .new]) { [weak self] item, _ in
      guard item.status == .failed else { return }
      NSLog("Animation playback failed: %@", item.error?.localizedDescription ?? "unknown error")
      DispatchQueue.main.async { self?.clear() }
    }
    playback.rate = rate
  }

  private func barrageFont(_ notice: Notice, size: CGFloat) -> NSFont {
    // NSFontManager uses a separate integer weight scale for family matching.
    let weight: (system: NSFont.Weight, family: Int)
    switch notice.fontWeight {
    case "ultraLight": weight = (.ultraLight, 2)
    case "light": weight = (.light, 3)
    case "regular": weight = (.regular, 5)
    case "medium": weight = (.medium, 6)
    case "semibold": weight = (.semibold, 8)
    case "black": weight = (.black, 11)
    default: weight = (.bold, 9)
    }
    if let family = notice.fontFamily, !family.isEmpty,
       let font = NSFontManager.shared.font(withFamily: family, traits: [], weight: weight.family, size: size) {
      return font
    }
    return NSFont.systemFont(ofSize: size, weight: weight.system)
  }

  // Deterministic motion, one independently animated layer per row.
  private func appendBarrage(in container: NSView, seconds: Double, notice: Notice,
    fontSize: Double, offset: CGFloat) -> Double {
    let text = notice.message.split(whereSeparator: { $0.isNewline }).joined(separator: " ")
    let font = barrageFont(notice, size: fontSize)
    let content = NSMutableAttributedString(string: text, attributes: [
      .font: font,
      .foregroundColor: parseColor(notice.barrageColor ?? "#FFDD75"),
    ])
    let size = content.size()
    let outline = min(4, max(0, notice.strokeWidth ?? 0))
    let range = NSRange(location: 0, length: content.length)
    content.addAttribute(.baselineOffset, value: -outline, range: range)
    let width = min(4096, max(40, ceil(size.width) + 4 + 2 * outline))
    let height = ceil(size.height)

    // Offscreen AppKit subviews can skip drawing. Animate the rendered text and
    // its background together in a layer group instead.
    let bubble = CALayer()
    if notice.backgroundOpacity != nil { bubble.opacity = Float(notice.barrageOpacity ?? 1) }
    bubble.frame = CGRect(x: 20, y: 8, width: width, height: height)
    func addText(_ string: NSAttributedString) {
      let layer = CATextLayer()
      layer.contentsScale = container.window?.backingScaleFactor ?? 2
      layer.frame = bubble.bounds.insetBy(dx: 0, dy: -outline)
      layer.alignmentMode = .center
      layer.truncationMode = .end
      layer.string = string
      bubble.addSublayer(layer)
    }
    if outline > 0 {
      // Core Text strokes straddle the glyph and use a percentage of the font size.
      // Paint the fill last so only the outer half of the stroke remains visible.
      let border = NSMutableAttributedString(attributedString: content)
      border.addAttributes([
        .strokeColor: parseColor(notice.strokeColor ?? "#000000"),
        .strokeWidth: 200 * outline / fontSize,
      ], range: range)
      addText(border)
    }
    addText(content)
    let group = CALayer()
    group.frame = CGRect(x: container.bounds.width, y: container.bounds.height - height - 16 - offset,
                         width: width + 40, height: height + 16)
    let alpha = notice.backgroundOpacity ?? 0.93
    if alpha > 0 {
      let background = parseColor(notice.barrageBackground ?? "#10212e")
      group.backgroundColor = background.withAlphaComponent(alpha).cgColor
      group.borderColor = NSColor.white.withAlphaComponent(0.2 * alpha).cgColor
      group.borderWidth = 1
    }
    group.cornerRadius = 12
    group.addSublayer(bubble)
    container.layer?.addSublayer(group)

    let distance = container.bounds.width + group.bounds.width
    let move = CABasicAnimation(keyPath: "transform.translation.x")
    move.fromValue = 0
    move.toValue = -distance
    move.timingFunction = CAMediaTimingFunction(name: .linear)
    if let travel = notice.travelSeconds {
      move.duration = travel
      move.repeatCount = .infinity
      // Center short notifications on the visible part of the pass.
      move.timeOffset = max(0, (travel - seconds) / 2)
      // Bound the offset loop independently of window cleanup. The model position is offscreen.
      let scroll = CAAnimationGroup()
      scroll.animations = [move]
      scroll.duration = seconds
      group.add(scroll, forKey: "barrage")
      return seconds
    }
    move.duration = min(300, max(seconds, distance / (notice.barrageSpeed ?? .infinity)))
    group.add(move, forKey: "barrage")
    return move.duration
  }

  private func parseColor(_ value: String) -> NSColor {
    let normalized = value.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()

    if normalized.hasPrefix("#") {
      let hex = String(normalized.dropFirst())
      if hex.count == 6, let intValue = Int(hex, radix: 16) {
        let r = CGFloat((intValue >> 16) & 0xFF) / 255.0
        let g = CGFloat((intValue >> 8) & 0xFF) / 255.0
        let b = CGFloat(intValue & 0xFF) / 255.0
        return NSColor(red: r, green: g, blue: b, alpha: 1.0)
      }
    }

    switch normalized {
    case "white":
      return .white
    case "black":
      return .black
    case "blue":
      return .blue
    case "green":
      return .green
    case "yellow":
      return .yellow
    case "gray", "grey":
      return .gray
    case "orange":
      return .orange
    case "purple":
      return .purple
    case "pink":
      return .systemPink
    case "cyan":
      return .cyan
    default:
      return .red
    }
  }

  private enum EdgeLightingStyle: String {
    case sweep, pulse, dual, dash, corner, rainbow
  }

  private struct EdgeGeometry {
    let frame: CGRect
    let path: CGPath
    let roundedRect: CGRect
    let cornerRadius: CGFloat
    let lineWidth: CGFloat
  }
  private func buildEdgeGeometry(
    frame: CGRect,
    lineWidth: CGFloat
  ) -> EdgeGeometry {
    let inset = max(4.0, lineWidth / 2.0 + 2.0)
    let roundedRect = frame.insetBy(dx: inset, dy: inset)
    let cornerRadius = max(16.0, lineWidth * 2.4)
    let path = CGPath(
      roundedRect: roundedRect,
      cornerWidth: cornerRadius,
      cornerHeight: cornerRadius,
      transform: nil
    )
    return EdgeGeometry(
      frame: frame,
      path: path,
      roundedRect: roundedRect,
      cornerRadius: cornerRadius,
      lineWidth: lineWidth
    )
  }

  private func applyEdgeStyle(
    style: EdgeLightingStyle,
    rootLayer: CALayer,
    geometry: EdgeGeometry,
    color: NSColor,
    opacity: CGFloat,
    trailFraction: CGFloat,
    cycleSeconds: CFTimeInterval,
    repeatCount: Int
  ) {
    switch style {
    case .sweep:
      rootLayer.addSublayer(
        buildSweepLayer(
          geometry: geometry,
          trailFraction: trailFraction,
          color: color,
          opacity: opacity,
          cycleSeconds: cycleSeconds,
          repeatCount: repeatCount,
          reverse: false
        )
      )
    case .pulse:
      rootLayer.addSublayer(
        buildPulseLayer(
          geometry: geometry,
          color: color,
          opacity: opacity,
          cycleSeconds: cycleSeconds,
          repeatCount: repeatCount
        )
      )
    case .dual:
      let primary = buildSweepLayer(
        geometry: geometry,
        trailFraction: trailFraction,
        color: color,
        opacity: opacity,
        cycleSeconds: cycleSeconds,
        repeatCount: repeatCount,
        reverse: false
      )
      let secondaryColor = color.blended(withFraction: 0.35, of: .white) ?? color
      let secondary = buildSweepLayer(
        geometry: geometry,
        trailFraction: trailFraction,
        color: secondaryColor,
        opacity: max(0.2, opacity * 0.86),
        cycleSeconds: cycleSeconds,
        repeatCount: repeatCount,
        reverse: true
      )
      rootLayer.addSublayer(primary)
      rootLayer.addSublayer(secondary)
    case .dash:
      rootLayer.addSublayer(
        buildDashLayer(
          geometry: geometry,
          color: color,
          opacity: opacity,
          cycleSeconds: cycleSeconds,
          repeatCount: repeatCount
        )
      )
    case .corner:
      rootLayer.addSublayer(
        buildCornerLayer(
          geometry: geometry,
          color: color,
          opacity: opacity,
          cycleSeconds: cycleSeconds,
          repeatCount: repeatCount
        )
      )
    case .rainbow:
      rootLayer.addSublayer(
        buildRainbowLayerGroup(
          geometry: geometry,
          baseColor: color,
          opacity: opacity,
          cycleSeconds: cycleSeconds,
          repeatCount: repeatCount
        )
      )
    }
  }

  private func buildSweepLayer(
    geometry: EdgeGeometry,
    trailFraction: CGFloat,
    color: NSColor,
    opacity: CGFloat,
    cycleSeconds: CFTimeInterval,
    repeatCount: Int,
    reverse: Bool
  ) -> CALayer {
    let trail = CALayer()
    trail.frame = geometry.frame
    trail.opacity = Float(opacity)
    trail.shadowColor = color.cgColor
    trail.shadowOffset = .zero
    trail.shadowRadius = max(6.0, geometry.lineWidth * 1.7)
    trail.shadowOpacity = Float(min(1.0, opacity + 0.12))

    // Two laps let the trail cross the path origin without clipping.
    let track = CGMutablePath()
    track.addPath(geometry.path)
    track.addPath(geometry.path)
    let lap: CGFloat = 0.5
    let travel = reverse ? -lap : lap
    let head = reverse ? 1.5 * lap : trailFraction * lap
    let steps = 32
    let highlight = color.blended(withFraction: 0.35, of: .white) ?? color

    // Nested strokes share a head. Source-over alpha 1/n adds equal brightness
    // steps toward the head without seams between adjacent segments.
    for n in (1...steps).reversed() {
      let stroke = CAShapeLayer()
      stroke.frame = trail.bounds
      stroke.path = track
      stroke.fillColor = nil
      stroke.lineWidth = geometry.lineWidth
      stroke.lineCap = .round
      let tint = n == 1 ? highlight : color
      stroke.strokeColor = tint.withAlphaComponent(1 / CGFloat(n)).cgColor
      let tail = head - travel * trailFraction * CGFloat(n) / CGFloat(steps)
      stroke.strokeStart = min(head, tail)
      stroke.strokeEnd = max(head, tail)

      let start = CABasicAnimation(keyPath: "strokeStart")
      start.fromValue = stroke.strokeStart
      start.toValue = stroke.strokeStart + travel
      let end = CABasicAnimation(keyPath: "strokeEnd")
      end.fromValue = stroke.strokeEnd
      end.toValue = stroke.strokeEnd + travel
      let sweep = CAAnimationGroup()
      sweep.animations = [start, end]
      sweep.duration = cycleSeconds
      sweep.repeatCount = Float(max(1, repeatCount))
      sweep.timingFunction = CAMediaTimingFunction(name: .linear)
      sweep.fillMode = .forwards
      sweep.isRemovedOnCompletion = false
      stroke.add(sweep, forKey: "edgeSweep")
      trail.addSublayer(stroke)
    }
    return trail
  }

  private func buildPulseLayer(
    geometry: EdgeGeometry,
    color: NSColor,
    opacity: CGFloat,
    cycleSeconds: CFTimeInterval,
    repeatCount: Int
  ) -> CAShapeLayer {
    let layer = CAShapeLayer()
    layer.frame = geometry.frame
    layer.path = geometry.path
    layer.fillColor = NSColor.clear.cgColor
    layer.strokeColor = color.withAlphaComponent(opacity).cgColor
    layer.lineWidth = geometry.lineWidth
    layer.lineCap = .round
    layer.shadowColor = color.cgColor
    layer.shadowOffset = .zero
    layer.shadowRadius = max(7.0, geometry.lineWidth * 1.9)
    layer.shadowOpacity = Float(min(1.0, opacity + 0.18))
    layer.opacity = Float(opacity)
    layer.strokeStart = 0
    layer.strokeEnd = 1

    addOpacityPulseAnimation(
      to: layer,
      minOpacity: max(0.22, opacity * 0.28),
      maxOpacity: min(1.0, opacity),
      duration: max(0.2, cycleSeconds / 2.0),
      repeatCount: max(1, repeatCount) * 2
    )

    let widthPulse = CABasicAnimation(keyPath: "lineWidth")
    widthPulse.fromValue = max(1.0, geometry.lineWidth * 0.75)
    widthPulse.toValue = geometry.lineWidth * 1.2
    widthPulse.autoreverses = true
    widthPulse.duration = max(0.2, cycleSeconds / 2.0)
    widthPulse.repeatCount = Float(max(1, repeatCount) * 2)
    widthPulse.timingFunction = CAMediaTimingFunction(name: .easeInEaseOut)
    widthPulse.fillMode = .forwards
    widthPulse.isRemovedOnCompletion = false
    layer.add(widthPulse, forKey: "pulseLineWidth")

    return layer
  }

  private func buildDashLayer(
    geometry: EdgeGeometry,
    color: NSColor,
    opacity: CGFloat,
    cycleSeconds: CFTimeInterval,
    repeatCount: Int
  ) -> CAShapeLayer {
    let layer = CAShapeLayer()
    layer.frame = geometry.frame
    layer.path = geometry.path
    layer.fillColor = NSColor.clear.cgColor
    layer.strokeColor = color.withAlphaComponent(opacity).cgColor
    layer.lineWidth = geometry.lineWidth
    layer.lineCap = .round
    layer.lineDashPattern = [
      NSNumber(value: max(4.0, Double(geometry.lineWidth * 1.2))),
      NSNumber(value: max(6.0, Double(geometry.lineWidth * 2.1))),
    ]
    layer.shadowColor = color.cgColor
    layer.shadowOffset = .zero
    layer.shadowRadius = max(6.0, geometry.lineWidth * 1.6)
    layer.shadowOpacity = Float(min(1.0, opacity + 0.1))
    layer.opacity = Float(opacity)
    layer.strokeStart = 0
    layer.strokeEnd = 1

    let dashCycle = max(50.0, Double(geometry.lineWidth * 14.0))
    let dashPhase = CABasicAnimation(keyPath: "lineDashPhase")
    dashPhase.fromValue = 0.0
    dashPhase.toValue = -dashCycle
    dashPhase.duration = cycleSeconds
    dashPhase.repeatCount = Float(max(1, repeatCount))
    dashPhase.timingFunction = CAMediaTimingFunction(name: .linear)
    dashPhase.fillMode = .forwards
    dashPhase.isRemovedOnCompletion = false
    layer.add(dashPhase, forKey: "dashFlow")

    addOpacityPulseAnimation(
      to: layer,
      minOpacity: max(0.25, opacity * 0.55),
      maxOpacity: min(1.0, opacity),
      duration: max(0.2, cycleSeconds / 2.0),
      repeatCount: max(1, repeatCount) * 2
    )

    return layer
  }

  private func buildCornerLayer(
    geometry: EdgeGeometry,
    color: NSColor,
    opacity: CGFloat,
    cycleSeconds: CFTimeInterval,
    repeatCount: Int
  ) -> CAShapeLayer {
    let segment = max(22.0, geometry.lineWidth * 3.2)
    let cornerPath = makeCornerPath(
      rect: geometry.roundedRect,
      cornerRadius: geometry.cornerRadius,
      segment: segment
    )

    let layer = CAShapeLayer()
    layer.frame = geometry.frame
    layer.path = cornerPath
    layer.fillColor = NSColor.clear.cgColor
    layer.strokeColor = color.withAlphaComponent(opacity).cgColor
    layer.lineWidth = max(1.0, geometry.lineWidth * 0.95)
    layer.lineCap = .round
    layer.shadowColor = color.cgColor
    layer.shadowOffset = .zero
    layer.shadowRadius = max(7.0, geometry.lineWidth * 2.0)
    layer.shadowOpacity = Float(min(1.0, opacity + 0.2))
    layer.opacity = Float(opacity)
    layer.strokeStart = 0
    layer.strokeEnd = 1

    let reveal = CABasicAnimation(keyPath: "strokeEnd")
    reveal.fromValue = 0.25
    reveal.toValue = 1.0
    reveal.autoreverses = true
    reveal.duration = max(0.2, cycleSeconds / 2.0)
    reveal.repeatCount = Float(max(1, repeatCount) * 2)
    reveal.timingFunction = CAMediaTimingFunction(name: .easeInEaseOut)
    reveal.fillMode = .forwards
    reveal.isRemovedOnCompletion = false
    layer.add(reveal, forKey: "cornerReveal")

    addOpacityPulseAnimation(
      to: layer,
      minOpacity: max(0.2, opacity * 0.45),
      maxOpacity: min(1.0, opacity),
      duration: max(0.2, cycleSeconds / 2.0),
      repeatCount: max(1, repeatCount) * 2
    )

    return layer
  }

  private func buildRainbowLayerGroup(
    geometry: EdgeGeometry,
    baseColor: NSColor,
    opacity: CGFloat,
    cycleSeconds: CFTimeInterval,
    repeatCount: Int
  ) -> CALayer {
    let container = CALayer()
    container.frame = geometry.frame

    let glowLayer = CAShapeLayer()
    glowLayer.frame = geometry.frame
    glowLayer.path = geometry.path
    glowLayer.fillColor = NSColor.clear.cgColor
    glowLayer.strokeColor = baseColor.withAlphaComponent(max(0.18, opacity * 0.26)).cgColor
    glowLayer.lineWidth = geometry.lineWidth * 1.35
    glowLayer.lineCap = .round
    glowLayer.shadowColor = baseColor.cgColor
    glowLayer.shadowOffset = .zero
    glowLayer.shadowRadius = max(9.0, geometry.lineWidth * 2.2)
    glowLayer.shadowOpacity = Float(min(1.0, opacity + 0.22))
    glowLayer.opacity = Float(max(0.2, opacity * 0.58))
    container.addSublayer(glowLayer)

    let gradient = CAGradientLayer()
    gradient.frame = geometry.frame
    gradient.colors = [
      NSColor.systemRed.withAlphaComponent(opacity).cgColor,
      NSColor.systemOrange.withAlphaComponent(opacity).cgColor,
      NSColor.systemYellow.withAlphaComponent(opacity).cgColor,
      NSColor.systemGreen.withAlphaComponent(opacity).cgColor,
      NSColor.cyan.withAlphaComponent(opacity).cgColor,
      NSColor.systemBlue.withAlphaComponent(opacity).cgColor,
      NSColor.systemPurple.withAlphaComponent(opacity).cgColor,
      NSColor.systemPink.withAlphaComponent(opacity).cgColor,
      NSColor.systemRed.withAlphaComponent(opacity).cgColor,
    ]
    gradient.locations = [
      NSNumber(value: 0.0),
      NSNumber(value: 0.14),
      NSNumber(value: 0.28),
      NSNumber(value: 0.42),
      NSNumber(value: 0.56),
      NSNumber(value: 0.7),
      NSNumber(value: 0.84),
      NSNumber(value: 0.92),
      NSNumber(value: 1.0),
    ]
    gradient.startPoint = CGPoint(x: 0.0, y: 0.0)
    gradient.endPoint = CGPoint(x: 1.0, y: 1.0)

    let maskLayer = CAShapeLayer()
    maskLayer.frame = geometry.frame
    maskLayer.path = geometry.path
    maskLayer.fillColor = NSColor.clear.cgColor
    maskLayer.strokeColor = NSColor.white.cgColor
    maskLayer.lineWidth = geometry.lineWidth
    maskLayer.lineCap = .round
    maskLayer.strokeStart = 0
    maskLayer.strokeEnd = 1
    gradient.mask = maskLayer
    container.addSublayer(gradient)

    let rotate = CABasicAnimation(keyPath: "transform.rotation.z")
    rotate.fromValue = 0.0
    rotate.toValue = Double.pi * 2.0
    rotate.duration = cycleSeconds
    rotate.repeatCount = Float(max(1, repeatCount))
    rotate.timingFunction = CAMediaTimingFunction(name: .linear)
    rotate.fillMode = .forwards
    rotate.isRemovedOnCompletion = false
    gradient.add(rotate, forKey: "rainbowRotate")

    let shift = CABasicAnimation(keyPath: "locations")
    shift.fromValue = [
      NSNumber(value: 0.0), NSNumber(value: 0.14), NSNumber(value: 0.28),
      NSNumber(value: 0.42), NSNumber(value: 0.56), NSNumber(value: 0.7),
      NSNumber(value: 0.84), NSNumber(value: 0.92), NSNumber(value: 1.0),
    ]
    shift.toValue = [
      NSNumber(value: 1.0), NSNumber(value: 1.14), NSNumber(value: 1.28),
      NSNumber(value: 1.42), NSNumber(value: 1.56), NSNumber(value: 1.7),
      NSNumber(value: 1.84), NSNumber(value: 1.92), NSNumber(value: 2.0),
    ]
    shift.duration = cycleSeconds
    shift.repeatCount = Float(max(1, repeatCount))
    shift.timingFunction = CAMediaTimingFunction(name: .linear)
    shift.fillMode = .forwards
    shift.isRemovedOnCompletion = false
    gradient.add(shift, forKey: "rainbowShift")

    addOpacityPulseAnimation(
      to: container,
      minOpacity: max(0.4, opacity * 0.64),
      maxOpacity: 1.0,
      duration: max(0.25, cycleSeconds / 2.0),
      repeatCount: max(1, repeatCount) * 2
    )

    return container
  }

  private func addOpacityPulseAnimation(
    to layer: CALayer,
    minOpacity: CGFloat,
    maxOpacity: CGFloat,
    duration: CFTimeInterval,
    repeatCount: Int
  ) {
    let pulse = CABasicAnimation(keyPath: "opacity")
    pulse.fromValue = minOpacity
    pulse.toValue = maxOpacity
    pulse.autoreverses = true
    pulse.duration = duration
    pulse.repeatCount = Float(max(1, repeatCount))
    pulse.timingFunction = CAMediaTimingFunction(name: .easeInEaseOut)
    pulse.fillMode = .forwards
    pulse.isRemovedOnCompletion = false
    layer.add(pulse, forKey: "opacityPulse")
  }

  private func makeCornerPath(
    rect: CGRect,
    cornerRadius: CGFloat,
    segment: CGFloat
  ) -> CGPath {
    let path = CGMutablePath()
    let seg = min(segment, min(rect.width, rect.height) * 0.28)
    let radius = max(8.0, min(cornerRadius, seg))

    path.move(to: CGPoint(x: rect.minX, y: rect.minY + seg))
    path.addLine(to: CGPoint(x: rect.minX, y: rect.minY + radius))
    path.addQuadCurve(
      to: CGPoint(x: rect.minX + radius, y: rect.minY),
      control: CGPoint(x: rect.minX, y: rect.minY)
    )
    path.addLine(to: CGPoint(x: rect.minX + seg, y: rect.minY))

    path.move(to: CGPoint(x: rect.maxX - seg, y: rect.minY))
    path.addLine(to: CGPoint(x: rect.maxX - radius, y: rect.minY))
    path.addQuadCurve(
      to: CGPoint(x: rect.maxX, y: rect.minY + radius),
      control: CGPoint(x: rect.maxX, y: rect.minY)
    )
    path.addLine(to: CGPoint(x: rect.maxX, y: rect.minY + seg))

    path.move(to: CGPoint(x: rect.maxX, y: rect.maxY - seg))
    path.addLine(to: CGPoint(x: rect.maxX, y: rect.maxY - radius))
    path.addQuadCurve(
      to: CGPoint(x: rect.maxX - radius, y: rect.maxY),
      control: CGPoint(x: rect.maxX, y: rect.maxY)
    )
    path.addLine(to: CGPoint(x: rect.maxX - seg, y: rect.maxY))

    path.move(to: CGPoint(x: rect.minX + seg, y: rect.maxY))
    path.addLine(to: CGPoint(x: rect.minX + radius, y: rect.maxY))
    path.addQuadCurve(
      to: CGPoint(x: rect.minX, y: rect.maxY - radius),
      control: CGPoint(x: rect.minX, y: rect.maxY)
    )
    path.addLine(to: CGPoint(x: rect.minX, y: rect.maxY - seg))

    return path
  }
}
