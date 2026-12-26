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

class MainFlutterWindow: NSWindow {
  override func awakeFromNib() {
    let flutterViewController = FlutterViewController()
    let windowFrame = self.frame
    self.contentViewController = flutterViewController
    self.setFrame(windowFrame, display: true)

    RegisterGeneratedPlugins(registry: flutterViewController)

    let games = FlutterMethodChannel(
      name: "dev.krlite.dimensions/game-window",
      binaryMessenger: flutterViewController.engine.binaryMessenger)
    games.setMethodCallHandler { call, reply in
      guard let pid = call.arguments as? Int32, pid > 0,
        let game = NSRunningApplication(processIdentifier: pid),
        isDirectChild(pid), !game.isTerminated
      else {
        reply(false)
        return
      }
      switch call.method {
      case "focus":
        if game.isHidden { game.unhide() }
        reply(game.activate(options: [.activateAllWindows]))
      case "close":
        reply(game.terminate())
      default:
        reply(FlutterMethodNotImplemented)
      }
    }

    super.awakeFromNib()
  }
}
