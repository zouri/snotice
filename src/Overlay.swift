import AppKit
import ServiceManagement

@_cdecl("login_item")
public func loginItem(_ change: Int32) -> Int32 {
  guard #available(macOS 13, *) else { return -1 }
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
  let flashColor, barrageColor, barrageLane: String?
  let flashDuration, edgeRepeat, barrageDuration, barrageRepeat: Int?
  let edgeWidth, edgeOpacity, barrageSpeed, barrageFontSize: Double?
  let edgeStyle, display: String?
  let showSound: Bool
  let soundName: String?
  let soundVolume, barrageOpacity: Double?
  let fillOpacity, laneFraction, travelSeconds, dismissSeconds: Double?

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
    if n.category == "sound" {
      if n.showSound { n.playSound() }
      reply(context, 200)
      return
    }
    if n.category.isEmpty {
      let raw = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
      Notifications.shared.send(n, payload: raw?["payload"] as? [String: Any] ?? [:]) { reply(context, $0) }
      return
    }
    let kind: Int32 = n.category == "barrage" ? 3 : (n.category == "flash_edge" ? 2 : 1)
    let duration = Double(n.flashDuration ?? n.barrageDuration ?? 500) / 1000
    let ok = NativeOverlay.shared.show(kind, min(duration, 300), notice: n)
    reply(context, ok ? 200 : 500)
  }
}

// All entry points and delayed cleanup run on the AppKit main thread.
@_cdecl("show_native")
public func showNative(_ kind: Int32, _ bytes: UnsafePointer<UInt8>, _ length: Int, _ seconds: Double) {
  precondition(Thread.isMainThread)
  guard let n = try? JSONDecoder().decode(Notice.self, from: Data(bytes: bytes, count: length)) else { return }
  if kind == 8 { n.playSound(); return }
  NativeOverlay.shared.show(kind, kind == 2 ? seconds / Double(n.edgeRepeat ?? 2) : seconds, notice: n)
}

@_cdecl("edit_network")
public func editNetwork(_ kind: Int32, _ address: UnsafePointer<CChar>, _ rules: UnsafePointer<CChar>,
  _ apply: @escaping @convention(c) (Int32, UnsafePointer<CChar>, UnsafePointer<CChar>, UnsafeMutablePointer<CChar>) -> Void) {
  guard let window = NSApp.keyWindow else { return }
  let alert = NSAlert()
  let fields: (String, String)
  switch kind {
  case 1:
    alert.messageText = "局域网组播"
    alert.informativeText = "IPv4 组播地址示例：239.255.86.42:8643。仅允许可信设备的 IP 或 CIDR，以英文逗号分隔。"
    fields = ("组播地址与端口", "来源白名单")
  case 2:
    alert.messageText = "MQTT 订阅"
    alert.informativeText = "地址格式：mqtt://主机:1883 或 mqtts://主机:8883。主题支持 + 和 # 通配符。"
    fields = ("Broker 地址", "订阅主题")
  default:
    alert.messageText = "HTTP 服务"
    alert.informativeText = "监听地址包含端口。白名单支持 IP 或 CIDR，以英文逗号分隔。非本机地址可能让其他设备访问服务。"
    fields = ("监听地址与端口", "IP 白名单")
  }
  let bind = NSTextField(string: String(cString: address))
  let allow = NSTextField(string: String(cString: rules))
  let stack = NSStackView(views: [NSTextField(labelWithString: fields.0), bind,
    NSTextField(labelWithString: fields.1), allow])
  stack.orientation = .vertical
  stack.alignment = .leading
  for field in [bind, allow] {
    field.widthAnchor.constraint(equalToConstant: 368).isActive = true
    field.cell?.isScrollable = true
    field.cell?.wraps = false
  }
  stack.frame.size = stack.fittingSize
  alert.accessoryView = stack
  alert.addButton(withTitle: kind == 0 ? "保存并重启" : "保存")
  alert.addButton(withTitle: "取消")
  alert.window.initialFirstResponder = bind
  func present() {
    alert.beginSheetModal(for: window) { result in
      guard result == .alertFirstButtonReturn else { return }
      var error = [CChar](repeating: 0, count: 1024)
      apply(kind, bind.stringValue, allow.stringValue, &error)
      if error[0] != 0 {
        alert.informativeText = String(cString: error)
        DispatchQueue.main.async { present() }
      }
    }
  }
  present()
}

@_cdecl("stop_effects")
func stopEffects() {
  DispatchQueue.main.async {
    NativeOverlay.shared.reset()
    for name in ["Glass", "Ping", "Pop"] { NSSound(named: NSSound.Name(name))?.stop() }
  }
}

private final class NativeOverlay {
  static let shared = NativeOverlay()
  private var outputs = [Int32: [ScreenOverlay]]()
  private init() {
    NotificationCenter.default.addObserver(forName: NSApplication.didChangeScreenParametersNotification,
      object: nil, queue: .main) { [weak self] _ in self?.reset() }
  }

  func reset() {
    outputs.values.joined().forEach { $0.clear() }
    outputs.removeAll()
  }

  @discardableResult
  func show(_ kind: Int32, _ seconds: Double, notice: Notice? = nil,
            style: String = "sweep", display: String = "primary") -> Bool {
    // A single trigger can display edge, fill and barrage at the same time.
    outputs.removeValue(forKey: kind)?.forEach { $0.clear() }
    let screens = NSScreen.screens
    guard let first = screens.first else { return false }
    let targets: [NSScreen]
    switch notice?.display ?? display {
    case "all": targets = screens
    case "cursor": targets = [screens.first { $0.frame.contains(NSEvent.mouseLocation) } ?? first]
    default: targets = [first]
    }
    for screen in targets {
      let output = ScreenOverlay()
      outputs[kind, default: []].append(output)
      output.show(kind, seconds, screen, notice, notice?.edgeStyle ?? style)
    }
    return true
  }
}

private final class ScreenOverlay {
  private var panel: NSPanel?

  func clear() {
    guard let window = panel else { return }
    window.orderOut(nil)
    window.contentView?.layer?.sublayers?.forEach { $0.removeAllAnimations() }
    window.contentView = nil
    window.close()
    panel = nil
  }

  func show(_ kind: Int32, _ seconds: Double, _ screen: NSScreen, _ notice: Notice?, _ style: String) {
    var frame = screen.frame
    var lifetime = seconds
    let fontSize = max(1, min(180, notice?.barrageFontSize ?? 30))
    let rows = notice?.barrageRepeat ?? 1
    let rowHeight = min(frame.height / CGFloat(rows), max(72, ceil(fontSize * 1.5) + 24))
    if kind == 3 {
      let height = rowHeight * CGFloat(rows)
      let offset: CGFloat
      switch notice?.barrageLane {
      case "middle": offset = (frame.height - height) / 2
      case "bottom": offset = max(0, frame.height - height - 40)
      default: offset = min(frame.height - height, round(frame.height * (notice?.laneFraction ?? 0.19)))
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
    if kind == 1 {
      window.backgroundColor = parseColor(notice?.flashColor ?? "red")
      window.alphaValue = 0
      NSAnimationContext.runAnimationGroup { context in
        context.duration = min(0.2, seconds / 3)
        window.animator().alphaValue = notice?.fillOpacity ?? 0.8
      }
      let fade = min(0.22, seconds / 2)
      DispatchQueue.main.asyncAfter(deadline: .now() + seconds) { [weak window] in
        NSAnimationContext.runAnimationGroup { context in
          context.duration = fade
          window?.animator().alphaValue = 0
        }
      }
      lifetime += fade
    } else if kind == 2 {
      let geometry = buildEdgeGeometry(frame: container.bounds, lineWidth: max(2,min(48, notice?.edgeWidth ?? 6)))
      let count = min(100, notice?.edgeRepeat ?? 2)
      let cycle = notice == nil ? seconds / 2 : max(0.5, seconds)
      lifetime = min(300, cycle * Double(count))
      applyEdgeStyle(style: EdgeLightingStyle.from(effect: style) ?? .sweep, rootLayer: container.layer!,
        geometry: geometry, color: parseColor(notice?.flashColor ?? "#19DFC0"),
        opacity: notice?.edgeOpacity ?? 1, cycleSeconds: cycle, repeatCount: count)
    } else {
      window.alphaValue = notice?.barrageOpacity ?? 1
      for row in 0..<rows {
        let travel = appendBarrage(in: container, seconds: seconds, notice: notice,
          fontSize: fontSize, offset: CGFloat(row) * rowHeight)
        lifetime = max(lifetime, travel)
      }
    }
    window.orderFrontRegardless()
    DispatchQueue.main.asyncAfter(deadline: .now() + lifetime) { [weak self, weak window] in
      guard let self, let window, self.panel === window else { return }
      self.clear()
    }
  }

  // Deterministic motion, one independently animated layer per row.
  private func appendBarrage(in container: NSView, seconds: Double, notice: Notice?,
    fontSize: Double, offset: CGFloat) -> Double {
    let text = notice?.message ?? "SNotice   ·   构建完成"
    let textColor = parseColor(notice?.barrageColor ?? "#FFDD75")
    let font = NSFont.systemFont(ofSize: CGFloat(fontSize), weight: .bold)
    let shadow = NSShadow()
    shadow.shadowColor = NSColor.black.withAlphaComponent(0.72)
    shadow.shadowOffset = NSSize(width: 0, height: -1)
    shadow.shadowBlurRadius = 8
    let attributes: [NSAttributedString.Key: Any] = [
      .font: font,
      .foregroundColor: textColor,
      .shadow: shadow,
    ]

    let sampleLabel = NSTextField(labelWithString: "")
    sampleLabel.attributedStringValue = NSAttributedString(
      string: text,
      attributes: attributes
    )
    sampleLabel.sizeToFit()

    let textWidth = min(4096, max(40.0, sampleLabel.fittingSize.width))
    let textHeight = max(20.0, sampleLabel.fittingSize.height)
    let bubbleInsetX: CGFloat = 20
    let bubbleInsetY: CGFloat = 8
    let startXNow = container.bounds.width + bubbleInsetX
    let rowY = container.bounds.height - textHeight - bubbleInsetY - offset
    let bubble = NSView(
      frame: NSRect(
        x: startXNow - bubbleInsetX,
        y: rowY - bubbleInsetY,
        width: textWidth + bubbleInsetX * 2.0,
        height: textHeight + bubbleInsetY * 2.0
      )
    )
    bubble.wantsLayer = true
    bubble.layer?.backgroundColor = NSColor(srgbRed: 0.063, green: 0.129, blue: 0.18, alpha: 0.93).cgColor
    bubble.layer?.borderColor = NSColor.white.withAlphaComponent(0.2).cgColor
    bubble.layer?.borderWidth = 1
    bubble.layer?.cornerRadius = 12

    let label = NSTextField(labelWithString: "")
    label.attributedStringValue = NSAttributedString(
      string: text,
      attributes: attributes
    )
    label.backgroundColor = .clear
    label.drawsBackground = false
    label.isBezeled = false
    label.isEditable = false
    label.isSelectable = false
    label.lineBreakMode = .byClipping
    label.maximumNumberOfLines = 1
    label.frame = NSRect(
      x: bubbleInsetX,
      y: bubbleInsetY,
      width: textWidth,
      height: textHeight
    )
    bubble.addSubview(label)
    container.addSubview(bubble)
    let move = CABasicAnimation(keyPath: "transform.translation.x")
    move.fromValue = 0
    let distance = container.bounds.width + (notice == nil ? 500 : textWidth + 40)
    move.toValue = -distance
    move.duration = notice?.travelSeconds ?? min(300, max(seconds, distance / (notice?.barrageSpeed ?? .infinity)))
    move.timingFunction = CAMediaTimingFunction(name: .linear)
    move.fillMode = .forwards
    move.isRemovedOnCompletion = false
    bubble.layer?.add(move, forKey: "barrage")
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

  private enum EdgeLightingStyle {
    case sweep
    case pulse
    case dual
    case dash
    case corner
    case rainbow

    static func from(effect: String) -> EdgeLightingStyle? {
      switch effect {
      case "edge", "edge_sweep", "sweep":
        return .sweep
      case "edge_pulse", "pulse":
        return .pulse
      case "edge_dual", "dual":
        return .dual
      case "edge_dash", "dash":
        return .dash
      case "edge_corner", "corner":
        return .corner
      case "edge_rainbow", "rainbow":
        return .rainbow
      default:
        return nil
      }
    }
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
    cycleSeconds: CFTimeInterval,
    repeatCount: Int
  ) {
    switch style {
    case .sweep:
      rootLayer.addSublayer(
        buildSweepLayer(
          geometry: geometry,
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
        color: color,
        opacity: opacity,
        cycleSeconds: cycleSeconds,
        repeatCount: repeatCount,
        reverse: false
      )
      let secondaryColor = color.blended(withFraction: 0.35, of: .white) ?? color
      let secondary = buildSweepLayer(
        geometry: geometry,
        color: secondaryColor,
        opacity: max(0.2, opacity * 0.86),
        cycleSeconds: cycleSeconds,
        repeatCount: repeatCount,
        reverse: true
      )
      secondary.strokeStart = 0.5
      secondary.strokeEnd = 0.68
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
    color: NSColor,
    opacity: CGFloat,
    cycleSeconds: CFTimeInterval,
    repeatCount: Int,
    reverse: Bool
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
    layer.shadowRadius = max(6.0, geometry.lineWidth * 1.7)
    layer.shadowOpacity = Float(min(1.0, opacity + 0.12))
    layer.opacity = Float(opacity)
    layer.strokeStart = reverse ? 0.5 : 0.0
    layer.strokeEnd = reverse ? 0.68 : 0.18

    let strokeStart = CABasicAnimation(keyPath: "strokeStart")
    let strokeEnd = CABasicAnimation(keyPath: "strokeEnd")

    if reverse {
      strokeStart.fromValue = 1.2
      strokeStart.toValue = 0.0
      strokeEnd.fromValue = 1.4
      strokeEnd.toValue = 0.2
    } else {
      strokeStart.fromValue = -0.2
      strokeStart.toValue = 1.0
      strokeEnd.fromValue = 0.0
      strokeEnd.toValue = 1.2
    }

    let sweep = CAAnimationGroup()
    sweep.animations = [strokeStart, strokeEnd]
    sweep.duration = cycleSeconds
    sweep.repeatCount = Float(max(1, repeatCount))
    sweep.timingFunction = CAMediaTimingFunction(name: .easeInEaseOut)
    sweep.fillMode = .forwards
    sweep.isRemovedOnCompletion = false
    layer.add(sweep, forKey: "edgeSweep")

    addOpacityPulseAnimation(
      to: layer,
      minOpacity: max(0.26, opacity * 0.48),
      maxOpacity: min(1.0, opacity),
      duration: max(0.2, cycleSeconds / 2.0),
      repeatCount: max(1, repeatCount) * 2
    )

    return layer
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
