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
  let title, message, category: String
  let display: String?
  let animation, animationPosition: String?
  let animationX, animationY: Double?
  let animationSize, animationSpeed, animationOpacity, animationInterval: Double?
  let animationRepeat: Int?
  let showSound: Bool
  let soundName: String?
  let soundVolume, dismissSeconds: Double?

  func playSound() {
    guard let name = soundName, name != "Default" else { NSSound.beep(); return }
    guard let sound = NSSound(named: NSSound.Name(name)) else { return }
    sound.stop()
    sound.volume = Float(soundVolume ?? 0.75)
    sound.play()
  }
}

private final class Notifications: NSObject, UNUserNotificationCenterDelegate {
  static let shared = Notifications()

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
    let submit = {
      guard DispatchTime.now() < deadline else { finish(500); return }
      let content = UNMutableNotificationContent()
      content.title = n.title
      content.body = n.message
      if n.showSound && n.soundName == "Default" { content.sound = .default }
      if !payload.isEmpty, let data = try? JSONSerialization.data(withJSONObject: payload) {
        content.userInfo = ["payload": String(decoding: data, as: UTF8.self)]
      }
      let request = UNNotificationRequest(identifier: UUID().uuidString, content: content, trigger: nil)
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
    guard n.category == "animation" else { reply(context, 400); return }
    let ok = NativeOverlay.shared.show(n)
    reply(context, ok ? 200 : 500)
  }
}

@_cdecl("snotice_reduce_motion")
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

func reducedMovieFrame(in visible: NSRect) -> NSRect {
  let width = min(480, max(1, visible.width - 32))
  return NSRect(x: visible.midX - width / 2, y: visible.minY + 20, width: width, height: 80)
}

private final class NativeOverlay {
  static let shared = NativeOverlay()
  private var outputs = [ScreenOverlay]()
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
    outputs.forEach { $0.clear() }
    outputs.removeAll()
  }

  func show(_ notice: Notice) -> Bool {
    guard let video = notice.animation.flatMap(AnimationLibrary.resolve) else { return false }
    reset()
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
      outputs.append(output)
      output.show(screen, notice, video)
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

  func show(_ screen: NSScreen, _ notice: Notice, _ video: URL) {
    let reduced = reduceMotion() != 0
    var lifetime = 4.0
    let frame = reduced ? reducedMovieFrame(in: screen.visibleFrame)
      : NSRect(origin: screen.visibleFrame.origin, size: NSSize(width: 1, height: 1))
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
      window.orderFrontRegardless()
    } else {
      let rate = Float(min(200, max(50, notice.animationSpeed ?? 100)) / 100)
      playsRemaining = min(10, max(1, notice.animationRepeat ?? 1))
      let interval = min(10, max(0, notice.animationInterval ?? 0))
      // The watchdog must allow every pass, including slow playback and seeks.
      lifetime = Double(playsRemaining) * (AnimationLibrary.maxDuration / Double(rate) + 5)
        + Double(playsRemaining - 1) * interval
      playAnimation(video, in: container, area: screen.visibleFrame, notice: notice, rate: rate, interval: interval)
    }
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
}
