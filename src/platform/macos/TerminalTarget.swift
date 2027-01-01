import AppKit

// Keep the exact running application, not a URL that could launch another copy.
struct TerminalTarget {
  private let app: NSRunningApplication
  private let device: String?
  private static let supported = [
    "com.apple.terminal", "com.googlecode.iterm2", "com.mitchellh.ghostty",
    "com.github.wez.wezterm", "com.microsoft.vscode",
  ]

  // Resolve the short-lived helper while it is waiting for the HTTP response.
  // A detached server without a terminal ancestor cannot identify its client.
  static func resolve(_ source: pid_t, precise: Bool, trace: Bool) -> TerminalTarget? {
    var path = [CChar](repeating: 0, count: 4096)
    guard proc_pidpath(source, &path, UInt32(path.count)) > 0,
          String(cString: path) == Bundle.main.executablePath else {
      if trace { NSLog("SNotice: terminal helper unavailable or executable mismatch") }
      return nil
    }
    var pid = source
    var device: String?
    defer {
      if trace && precise { NSLog("SNotice: terminal tty=\(device != nil) device=\(device ?? "none")") }
    }
    for depth in 0..<32 {
      guard pid > 1 else { break }
      if let app = NSRunningApplication(processIdentifier: pid),
         let bundle = app.bundleIdentifier?.lowercased(), supported.contains(bundle) {
        if trace { NSLog("SNotice: terminal bundle=\(bundle) pid=\(pid) ancestor_depth=\(depth)") }
        return TerminalTarget(app: app, device: device)
      }
      var info = proc_bsdinfo()
      let size = Int32(MemoryLayout.size(ofValue: info))
      guard proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, &info, size) == size else { break }
      if precise, device == nil, info.e_tdev != UInt32.max,
         let name = devname(dev_t(bitPattern: info.e_tdev), S_IFCHR) {
        let value = String(cString: name)
        if value.range(of: #"^ttys[0-9]+$"#, options: .regularExpression) != nil {
          device = "/dev/" + value
        }
      }
      pid = pid_t(info.pbi_ppid)
    }
    return nil
  }

  // Only the kernel-derived tty is substituted. No event text or command is evaluated.
  static func script(bundle: String, device: String) -> String? {
    guard device.range(of: #"\A/dev/ttys[0-9]+\z"#, options: .regularExpression) != nil else { return nil }
    switch bundle {
    case "com.apple.terminal":
      return """
        tell application id "com.apple.Terminal"
          repeat with w in windows
            repeat with t in tabs of w
              if tty of t is "\(device)" then
                set selected of t to true
                set miniaturized of w to false
                set index of w to 1
                return true
              end if
            end repeat
          end repeat
        end tell
        return false
        """
    case "com.googlecode.iterm2":
      return """
        tell application id "com.googlecode.iterm2"
          repeat with w in windows
            repeat with t in tabs of w
              repeat with s in sessions of t
                if tty of s is "\(device)" then
                  select w
                  select t
                  select s
                  return true
                end if
              end repeat
            end repeat
          end repeat
        end tell
        return false
        """
    case "com.mitchellh.ghostty":
      return """
        tell application id "com.mitchellh.ghostty"
          repeat with w in windows
            repeat with t in tabs of w
              repeat with s in terminals of t
                if tty of s is "\(device)" then
                  activate window w
                  select tab t
                  focus s
                  return true
                end if
              end repeat
            end repeat
          end repeat
        end tell
        return false
        """
    default: return nil
    }
  }

  func activate(trace: Bool) {
    guard !app.isTerminated else {
      if trace { NSLog("SNotice: terminal exited before click") }
      return
    }
    var error: NSDictionary?
    let script = device.flatMap { Self.script(bundle: app.bundleIdentifier?.lowercased() ?? "", device: $0) }
    let matched = script.flatMap { NSAppleScript(source: "with timeout of 2 seconds\n" + $0 + "\nend timeout") }?
      .executeAndReturnError(&error).booleanValue == true
    if let code = error?[NSAppleScript.errorNumber] {
      NSLog("SNotice: terminal selection failed (%@)", String(describing: code))
    }
    app.activate(options: [])
    if trace {
      DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) {
        NSLog("SNotice: terminal active=\(app.isActive) exact=\(matched)")
      }
    }
  }
}
