import AppKit

// Compile against installed scripting dictionaries without sending Apple events.
@main
struct TerminalScripts {
  static func main() {
    for bundle in ["com.apple.Terminal", "com.googlecode.iterm2", "com.mitchellh.ghostty"] {
      let id = bundle.lowercased()
      precondition(TerminalTarget.script(bundle: id, device: "/dev/ttys001\n") == nil)
      guard NSWorkspace.shared.urlForApplication(withBundleIdentifier: bundle) != nil else {
        print("Skipped missing application: \(bundle)")
        continue
      }
      let source = TerminalTarget.script(bundle: id, device: "/dev/ttys001")!
      let script = NSAppleScript(source: "with timeout of 2 seconds\n" + source + "\nend timeout")!
      var error: NSDictionary?
      precondition(script.compileAndReturnError(&error), "\(bundle): \(String(describing: error))")
      print("Compiled \(bundle)")
    }
    precondition(TerminalTarget.script(bundle: "other", device: "/dev/ttys001") == nil)
  }
}
