import Cocoa
import FlutterMacOS
import Darwin

private final class NavigationEntry {
  let attempt: String
  let session: HostSession
  let server: HostServer
  var process: (pid: pid_t, started: UInt64)?
  var lastState: String?

  init(attempt: String, session: HostSession, server: HostServer) {
    self.attempt = attempt
    self.session = session
    self.server = server
  }
}

final class NavigationHost {
  private let channel: FlutterMethodChannel
  private var entries: [String: NavigationEntry] = [:]

  init(channel: FlutterMethodChannel) {
    self.channel = channel
    NSWorkspace.shared.notificationCenter.addObserver(
      self, selector: #selector(frontmostChanged(_:)), name: NSWorkspace.didActivateApplicationNotification,
      object: nil)
  }

  deinit {
    NSWorkspace.shared.notificationCenter.removeObserver(self)
    entries.values.forEach { $0.server.stop() }
  }

  func prepare() -> [String: Any]? {
    guard #available(macOS 14.0, *), let resources = Bundle.main.resourceURL,
      FileManager.default.isReadableFile(atPath: resources.appendingPathComponent(
        "DimensionsNavigation/libT1Activation.dylib").path) else { return nil }

    let attempt = UUID().uuidString
    let nonce = UUID().uuidString
    let session = HostSession(attempt: attempt, launchNonce: nonce)
    guard let server = try? HostServer(session: session) else { return nil }
    let entry = NavigationEntry(attempt: attempt, session: session, server: server)
    entries[attempt] = entry

    session.onSnapshot = { [weak self, weak entry] _ in
      DispatchQueue.main.async {
        guard let self, let entry, self.entries[attempt] === entry else { return }
        // Read the current snapshot rather than replaying queued, stale callbacks.
        self.publishState(entry)
      }
    }
    session.onExplicitPeerSelection = { [weak self, weak entry] request, click in
      DispatchQueue.main.async {
        guard let self, let entry, self.entries[attempt] === entry else { return }
        self.handleExplicitSelection(request, click: click, entry: entry)
      }
    }
    server.start()
    return ["attempt": attempt, "nonce": nonce, "port": Int(server.port)]
  }

  func bind(attempt: String, pid: pid_t) -> Bool {
    // Java may not have registered its AppKit application at spawn time.
    guard pid > 0, let entry = entries[attempt], entry.process == nil,
      let started = childStart(pid) else { return false }
    entry.process = (pid, started)
    entry.session.bindLaunchedProcess(pid: pid) { childStart(pid) == started }
    return true
  }

  func end(attempt: String) {
    guard let entry = entries.removeValue(forKey: attempt) else { return }
    entry.server.stop()
  }

  @objc private func frontmostChanged(_ notification: Notification) {
    for entry in entries.values { publishState(entry) }
  }

  private func publishState(_ entry: NavigationEntry) {
    guard let (pid, started) = entry.process else { return }
    let snapshot = entry.session.snapshot()
    let state: String
    if snapshot.confirmed {
      state = NSWorkspace.shared.frontmostApplication?.processIdentifier == pid ? "foreground" : "background"
    } else {
      // The JVM can be running before Fabric initializes. A pending ACK isn't a disconnect.
      guard !snapshot.connected, entry.lastState != nil else { return }
      state = "disconnected"
    }
    guard state != entry.lastState, childStart(pid) == started else { return }
    entry.lastState = state
    channel.invokeMethod("navigationState", arguments: [
      "attempt": entry.attempt, "pid": Int(pid), "state": state,
    ])
  }

  private func handleExplicitSelection(_ request: SessionSnapshot, click: UInt64, entry: NavigationEntry) {
    guard let (pid, started) = entry.process, childStart(pid) == started,
      let game = NSRunningApplication(processIdentifier: pid), !game.isTerminated,
      let front = NSWorkspace.shared.frontmostApplication?.processIdentifier,
      request.canActivate(current: entry.session.snapshot(), front: front,
        host: NSRunningApplication.current.processIdentifier, game: pid,
        click: click, now: clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW))
    else { return }

    if request.selection == "game" {
      _ = game.activate(options: [])
      return
    }

    // This callback is reached only after the JVM's explicit request has been
    // acknowledged. Tell Dart before asking AppKit to transfer foreground.
    channel.invokeMethod("navigationReturn", arguments: ["attempt": entry.attempt, "pid": Int(pid)])
    if #available(macOS 14.0, *) {
      _ = NSRunningApplication.current.activate(from: game, options: [])
    }
  }
}

private func childStart(_ pid: pid_t) -> UInt64? {
  var info = proc_bsdinfo()
  let size = Int32(MemoryLayout<proc_bsdinfo>.size)
  guard proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, &info, size) == size,
    info.pbi_ppid == UInt32(getpid()) else { return nil }
  return info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec
}
