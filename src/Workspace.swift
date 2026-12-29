import AppKit
import WebKit

typealias Request = @convention(c) (UnsafePointer<CChar>) -> UnsafeMutablePointer<CChar>?
typealias Release = @convention(c) (UnsafeMutablePointer<CChar>) -> Void

// Only the compiled-in document is allowed to use the private panel bridge.
private final class Workspace: NSObject, WKUIDelegate, WKNavigationDelegate {
  static let shared = Workspace()
  private var view: WKWebView?
  private var request: Request?
  private var release: Release?

  func open(_ html: String, index: Int32, request: @escaping Request, release: @escaping Release) {
    self.request = request
    self.release = release
    guard let container = NSApp.windows.first(where: { $0.title == "SNotice" })?.contentView else {
      NSLog("SNotice window unavailable")
      return
    }
    if let view {
      view.isHidden = false
      view.evaluateJavaScript("reloadWorkspace(\(index))")
      view.window?.makeFirstResponder(view)
      return
    }
    let configuration = WKWebViewConfiguration()
    configuration.websiteDataStore = .nonPersistent()
    let web = WKWebView(frame: container.bounds, configuration: configuration)
    web.autoresizingMask = [.width, .height]
    web.uiDelegate = self
    web.navigationDelegate = self
    container.addSubview(web)
    self.view = web
    web.loadHTMLString(html.replacingOccurrences(of: "__INITIAL_PAGE__", with: String(index)), baseURL: nil)
    container.window?.makeFirstResponder(web)
  }

  func refresh() {
    guard let view, !view.isHidden else { return }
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
      if op == "copy", message.count == 2, let value = message[1] as? String {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(value, forType: .string)
        completionHandler("{}")
        return
      }
      if op == "advanced" {
        webView.isHidden = true
        webView.window?.makeFirstResponder(webView.superview)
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
