import Cocoa
import FlutterMacOS

// A session may finish between selecting its tab and handling the platform call.
private func isDirectChild(_ pid: pid_t) -> Bool {
  var query = [CTL_KERN, KERN_PROC, KERN_PROC_PID, pid]
  var info = kinfo_proc()
  var size = MemoryLayout<kinfo_proc>.stride
  return sysctl(&query, 4, &info, &size, nil, 0) == 0
    && size == MemoryLayout<kinfo_proc>.stride && info.kp_eproc.e_ppid == getpid()
}

// Rust checks both log descriptors and the instance lock. Recheck the native
// process creation time here to close the gap between the two calls.
private func sameLaunch(_ pid: pid_t, _ started: Int64) -> Bool {
  var info = proc_bsdinfo()
  let size = Int32(MemoryLayout<proc_bsdinfo>.size)
  guard started > 0, proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, &info, size) == size else { return false }
  return info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec == UInt64(started)
}

class MainFlutterWindow: NSWindow {
  // Flutter decides whether this click landed on empty chrome, not on a tab.
  // AppKit needs the original mouse-down event even if a drag has already begun.
  private var mouseDownEvent: NSEvent?
  private var titlebarChannel: FlutterMethodChannel?
  private var navigationHost: NavigationHost?

  @IBAction func showWorkspaceSettings(_ sender: Any?) {
    titlebarChannel?.invokeMethod("settings", arguments: nil)
  }

  @IBAction func findInLibrary(_ sender: Any?) {
    titlebarChannel?.invokeMethod("findInLibrary", arguments: nil)
  }

  @IBAction func newInstance(_ sender: Any?) {
    titlebarChannel?.invokeMethod("newInstance", arguments: nil)
  }

  override func sendEvent(_ event: NSEvent) {
    if event.type == .leftMouseDown { mouseDownEvent = event }
    if event.type == .leftMouseUp { mouseDownEvent = nil }
    super.sendEvent(event)
  }

  private func dragTitlebar() {
    guard let event = mouseDownEvent, !styleMask.contains(.fullScreen) else { return }
    mouseDownEvent = nil
    if event.clickCount == 2 {
      switch UserDefaults.standard.string(forKey: "AppleActionOnDoubleClick") {
      case "Minimize": performMiniaturize(nil)
      case "None": break
      case "Fill":
        if let screen { setFrame(screen.visibleFrame, display: true, animate: true) }
      default: performZoom(nil)
      }
    } else {
      performDrag(with: event)
    }
  }

  override func awakeFromNib() {
    let flutterViewController = FlutterViewController()
    let windowFrame = self.frame
    styleMask.insert(.fullSizeContentView)
    titleVisibility = .hidden
    titlebarAppearsTransparent = true
    titlebarSeparatorStyle = .none
    // Let AppKit position the traffic lights at the unified toolbar height.
    toolbarStyle = .unified
    toolbar = NSToolbar(identifier: "DimensionsWorkspace")
    toolbar?.displayMode = .iconOnly
    self.contentViewController = flutterViewController
    contentMinSize = NSSize(width: 800, height: 600)
    self.setFrame(windowFrame, display: true)

    RegisterGeneratedPlugins(registry: flutterViewController)

    let titlebar = FlutterMethodChannel(
      name: "dev.krlite.dimensions/titlebar",
      binaryMessenger: flutterViewController.engine.binaryMessenger)
    titlebarChannel = titlebar
    titlebar.setMethodCallHandler { [weak self] call, reply in
      guard call.method == "drag" else { return reply(FlutterMethodNotImplemented) }
      self?.dragTitlebar()
      reply(nil)
    }

    let icons = FlutterMethodChannel(
      name: "dev.krlite.dimensions/icon",
      binaryMessenger: flutterViewController.engine.binaryMessenger)
    icons.setMethodCallHandler { call, reply in
      guard call.method == "set", let path = call.arguments as? String else {
        return reply(FlutterMethodNotImplemented)
      }
      guard let icon = NSImage(contentsOfFile: path) else { return reply(false) }
      NSApp.applicationIconImage = icon
      reply(true)
    }

    let games = FlutterMethodChannel(
      name: "dev.krlite.dimensions/game-window",
      binaryMessenger: flutterViewController.engine.binaryMessenger)
    let navigation = NavigationHost(channel: games)
    navigationHost = navigation
    games.setMethodCallHandler { call, reply in
      switch call.method {
      case "prepareNavigation":
        reply(navigation.prepare())
      case "bindNavigation":
        guard let arguments = call.arguments as? [String: Any],
          let attempt = arguments["attempt"] as? String,
          let number = arguments["pid"] as? NSNumber,
          let pid = Int32(exactly: number.int64Value)
        else { return reply(false) }
        reply(navigation.bind(attempt: attempt, pid: pid))
      case "endNavigation":
        guard let attempt = call.arguments as? String else {
          return reply(FlutterMethodNotImplemented)
        }
        navigation.end(attempt: attempt)
        reply(nil)
      case "focus", "close":
        let recovered = call.arguments as? [Int64]
        guard let pid = (call.arguments as? Int32) ?? recovered?.first.flatMap({ Int32(exactly: $0) }), pid > 0,
          let game = NSRunningApplication(processIdentifier: pid), !game.isTerminated,
          recovered.map({ $0.count == 2 && sameLaunch(pid, $0[1]) }) ?? isDirectChild(pid)
        else { return reply(false) }
        if call.method == "focus" {
          if game.isHidden { game.unhide() }
          reply(game.activate(options: [.activateAllWindows]))
        } else {
          reply(game.terminate())
        }
      default:
        reply(FlutterMethodNotImplemented)
      }
    }

    super.awakeFromNib()
  }
}
