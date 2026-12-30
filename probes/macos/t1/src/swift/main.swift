import AppKit
import Foundation

struct Configuration {
    let java: String
    let classes: String
    let regression: Bool
    let glfw: Bool
    let standalone: Bool

    static func parse() -> Configuration {
        var java: String?
        var classes: String?
        var regression = false
        var glfw = false
        var standalone = false
        let arguments = CommandLine.arguments
        var index = 1
        while index < arguments.count {
            switch arguments[index] {
            case "--java": index += 1; java = arguments[index]
            case "--classes": index += 1; classes = arguments[index]
            case "--headless-regression": regression = true
            case "--glfw": glfw = true
            case "--standalone": standalone = true; glfw = true
            default:
                fputs("Unknown argument: \(arguments[index])\n", stderr)
                exit(2)
            }
            index += 1
        }

        let executable = URL(fileURLWithPath: arguments[0]).standardizedFileURL
        let resources = executable.deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("Resources")
        let packagedJava = resources.appendingPathComponent("runtime/bin/java").path
        let packagedClasses = resources.appendingPathComponent("classes").path
        return Configuration(
            java: java ?? packagedJava,
            classes: classes ?? packagedClasses,
            regression: regression,
            glfw: glfw || FileManager.default.fileExists(atPath: resources.appendingPathComponent("lwjgl").path),
            standalone: standalone
        )
    }
}

final class ProbeDelegate: NSObject, NSApplicationDelegate {
    private let configuration: Configuration
    private let attempt = UUID().uuidString
    private let nonce = UUID().uuidString
    private var session: HostSession!
    private var server: HostServer!
    private var gameProcess: Process!
    private var window: NSWindow!
    private var tabs: NSSegmentedControl!
    private var statusLabel: NSTextField!
    private var generationLabel: NSTextField!
    #if T1_MINECRAFT && !T1_LOCAL
    private lazy var signIn = NSButton(title: "使用 Microsoft 登录并启动", target: self, action: #selector(authorizeGame))

    @objc private func authorizeGame() {
        guard signIn.isEnabled, gameProcess == nil else { return }
        signIn.isEnabled = false
        statusLabel.stringValue = "请在浏览器中完成 Microsoft 登录。"
        DispatchQueue.global(qos: .userInitiated).async {
            let fd = t1_sign_in { error in
                let message = String(cString: error!)
                DispatchQueue.main.async {
                    guard let host = NSApp.delegate as? ProbeDelegate else { return }
                    host.statusLabel.stringValue = message
                    host.signIn.isEnabled = true
                }
            }
            guard fd >= 0 else { return }
            let input = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
            DispatchQueue.main.async {
                defer { try? input.close() }
                guard let host = NSApp.delegate as? ProbeDelegate, host.window.isVisible else { return }
                host.signIn.isHidden = true
                host.startGame(input: input)
            }
        }
    }
    #endif

    init(configuration: Configuration) {
        self.configuration = configuration
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        session = HostSession(attempt: attempt, launchNonce: nonce)
        do {
            server = try HostServer(session: session)
        } catch {
            presentFatal("Could not open loopback protocol: \(error)")
            return
        }
        buildWindow()
        session.onSnapshot = { [weak self] _ in
            DispatchQueue.main.async {
                guard let self else { return }
                self.render(self.session.snapshot())
            }
        }
        session.onExplicitPeerSelection = { [weak self] request, click in
            DispatchQueue.main.async { self?.activateExplicitSelection(request, click: click) }
        }
        server.start()
        #if T1_MINECRAFT && !T1_LOCAL
        statusLabel.stringValue = "Minecraft 1.21.11 (Fabric)"
        #else
        startGame(input: nil)
        #endif
        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: false)
    }

    private func startGame(input: FileHandle?) {
        do {
            #if T1_MINECRAFT
            #if !T1_LOCAL
            guard let input else { return }
            #endif
            gameProcess = try Minecraft().process(input: input, port: server.port, attempt: attempt, nonce: nonce)
            try gameProcess.run()
            #else
            gameProcess = try launchGame()
            #endif
            let process = gameProcess!
            session.bindLaunchedProcess(pid: process.processIdentifier) { [weak process] in process?.isRunning == true }
            process.terminationHandler = { [weak self] process in
                DispatchQueue.main.async {
                    self?.statusLabel.stringValue = "JVM exited (status \(process.terminationStatus)); workspace remains usable"
                    self?.tabs.setEnabled(false, forSegment: 2)
                }
            }
        } catch {
            statusLabel.stringValue = "JVM launch failed: \(error). Native workspace remains usable."
            tabs.setEnabled(false, forSegment: 2)
            return
        }
        render(session.snapshot())
    }

    func applicationWillTerminate(_ notification: Notification) {
        server?.stop()
        // Deliberately do not terminate the JVM: loss of the control host must not kill the native game.
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { true }

    private func buildWindow() {
        window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 760, height: 440),
            styleMask: [.titled, .closable, .miniaturizable, .resizable],
            backing: .buffered,
            defer: false
        )
        #if T1_LOCAL
        window.title = "Dimensions T1 — 本地离线账户"
        #else
        window.title = "Dimensions T1 Native Host"
        #endif
        window.center()
        window.minSize = NSSize(width: 640, height: 360)

        let root = NSStackView()
        root.orientation = .vertical
        root.alignment = .leading
        root.spacing = 18
        root.edgeInsets = NSEdgeInsets(top: 22, left: 22, bottom: 22, right: 22)
        root.translatesAutoresizingMaskIntoConstraints = false

        let title = NSTextField(labelWithString: "Workspace")
        title.font = .systemFont(ofSize: 22, weight: .semibold)
        root.addArrangedSubview(title)

        tabs = NSSegmentedControl(labels: ["Home", "Library", "Game"], trackingMode: .selectOne, target: self, action: #selector(tabSelected(_:)))
        tabs.selectedSegment = 0
        tabs.setWidth(130, forSegment: 0)
        tabs.setWidth(130, forSegment: 1)
        tabs.setWidth(130, forSegment: 2)
        tabs.setEnabled(false, forSegment: 2)
        root.addArrangedSubview(tabs)

        let content = NSBox()
        content.boxType = .custom
        content.cornerRadius = 12
        content.fillColor = NSColor.controlBackgroundColor
        content.borderColor = NSColor.separatorColor
        content.titlePosition = .noTitle
        content.translatesAutoresizingMaskIntoConstraints = false
        #if T1_MINECRAFT
        let contentLabel = NSTextField(wrappingLabelWithString: "在游戏标题或暂停菜单中选择“返回启动器”。")
        #if !T1_LOCAL
        signIn.translatesAutoresizingMaskIntoConstraints = false
        content.contentView?.addSubview(signIn)
        #endif
        #else
        let contentLabel = NSTextField(wrappingLabelWithString: configuration.glfw
            ? "Use Return to Launcher or F6 in the game window."
            : "Select Game to switch to the JVM. Choose Home or Library there to return.")
        #endif
        contentLabel.font = .systemFont(ofSize: 15)
        contentLabel.translatesAutoresizingMaskIntoConstraints = false
        content.contentView?.addSubview(contentLabel)
        root.addArrangedSubview(content)
        NSLayoutConstraint.activate([
            content.heightAnchor.constraint(greaterThanOrEqualToConstant: 190),
            content.widthAnchor.constraint(equalTo: root.widthAnchor, constant: -(root.edgeInsets.left + root.edgeInsets.right)),
            contentLabel.leadingAnchor.constraint(equalTo: content.contentView!.leadingAnchor, constant: 20),
            contentLabel.trailingAnchor.constraint(equalTo: content.contentView!.trailingAnchor, constant: -20),
            contentLabel.centerYAnchor.constraint(equalTo: content.contentView!.centerYAnchor)
        ])

        #if T1_MINECRAFT && !T1_LOCAL
        NSLayoutConstraint.activate([
            signIn.leadingAnchor.constraint(equalTo: contentLabel.leadingAnchor),
            signIn.topAnchor.constraint(equalTo: contentLabel.bottomAnchor, constant: 12)
        ])
        #endif
        statusLabel = NSTextField(labelWithString: "Starting session…")
        statusLabel.textColor = .secondaryLabelColor
        root.addArrangedSubview(statusLabel)
        generationLabel = NSTextField(labelWithString: "")
        generationLabel.textColor = .tertiaryLabelColor
        root.addArrangedSubview(generationLabel)

        let view = NSView()
        view.addSubview(root)
        NSLayoutConstraint.activate([
            root.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            root.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            root.topAnchor.constraint(equalTo: view.topAnchor),
            root.bottomAnchor.constraint(equalTo: view.bottomAnchor)
        ])
        window.contentView = view
    }

    @objc private func tabSelected(_ sender: NSSegmentedControl) {
        let values = ["home", "library", "game"]
        let target = values[sender.selectedSegment]
        if !session.selectFromHost(target) {
            render(session.snapshot())
            NSSound.beep()
        }
    }

    private func render(_ snapshot: SessionSnapshot) {
        guard tabs != nil else { return }
        let values = ["home", "library", "game"]
        tabs.selectedSegment = values.firstIndex(of: snapshot.selection) ?? 0
        tabs.setEnabled(snapshot.confirmed, forSegment: 2)
        statusLabel.stringValue = snapshot.status
        generationLabel.stringValue = "Session \(attempt.prefix(8)), generation \(snapshot.generation)"
    }

    private func activateExplicitSelection(_ request: SessionSnapshot, click: UInt64) {
        guard let gameProcess, gameProcess.isRunning,
              let game = NSRunningApplication(processIdentifier: gameProcess.processIdentifier),
              let front = NSWorkspace.shared.frontmostApplication?.processIdentifier,
              request.canActivate(current: session.snapshot(), front: front,
                host: NSRunningApplication.current.processIdentifier, game: game.processIdentifier,
                click: click, now: clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW))
        else { return }
        let allowed: Bool
        if request.selection == "game" {
            allowed = game.activate(options: [])
        } else if #available(macOS 14.0, *) {
            allowed = NSRunningApplication.current.activate(from: game, options: [])
        } else {
            return
        }
        if !allowed {
            statusLabel.stringValue = "Activation declined. The native windows remain available."
        }
    }

    private func launchGame() throws -> Process {
        guard FileManager.default.isExecutableFile(atPath: configuration.java) else {
            throw NSError(domain: "T1Probe", code: 1, userInfo: [NSLocalizedDescriptionKey: "Java executable not found at \(configuration.java)"])
        }
        let process = Process()
        process.executableURL = URL(fileURLWithPath: configuration.java)
        let bridge = URL(fileURLWithPath: configuration.classes).deletingLastPathComponent()
            .appendingPathComponent("libT1Activation.dylib").path
        var args = ["--enable-native-access=ALL-UNNAMED", "-Dt1.activation=\(bridge)", "-Dt1.hostPID=\(getpid())"]
        if configuration.glfw {
            let libs = URL(fileURLWithPath: configuration.classes).deletingLastPathComponent().appendingPathComponent("lwjgl")
            let layers = libs.deletingLastPathComponent().appendingPathComponent("libGlfwLayers.dylib")
            args += ["-XstartOnFirstThread", "-Djava.awt.headless=true", "-Dt1.layers=\(layers.path)",
                     "-cp", "\(configuration.classes):\(libs.path)/*", "GlfwGame"]
        } else {
            args += ["-cp", configuration.classes, "T1Game"]
        }
        let connection = configuration.standalone ? ["--standalone"] : ["--port", String(server.port), "--attempt", attempt, "--nonce", nonce]
        process.arguments = args + connection
        try process.run()
        return process
    }

    private func presentFatal(_ text: String) {
        let alert = NSAlert()
        alert.messageText = "T1 probe could not start"
        alert.informativeText = text
        alert.runModal()
        NSApp.terminate(nil)
    }
}

func runRegression(configuration: Configuration) -> Int32 {
    let attempt = UUID().uuidString
    let nonce = UUID().uuidString
    let session = HostSession(attempt: attempt, launchNonce: nonce)
    let server: HostServer
    do {
        server = try HostServer(session: session)
    } catch {
        fputs("HOST REGRESSION FAIL server: \(error)\n", stderr)
        return 1
    }
    if let scenario = ProcessInfo.processInfo.environment["T1_FABRIC_REGRESSION"] {
        return runFabricRegression(configuration, session, server, attempt, nonce, scenario)
    }
    let activationLock = NSLock()
    var activations: [String] = []
    session.onExplicitPeerSelection = { snapshot, _ in
        activationLock.withLock { activations.append(snapshot.selection) }
    }
    session.onSnapshot = { [weak session] snapshot in
        if snapshot.confirmed && snapshot.generation == 0 {
            _ = session?.selectFromHost("game")
        }
    }
    server.start()
    let process = Process()
    process.executableURL = URL(fileURLWithPath: configuration.java)
    process.arguments = ["-Djava.awt.headless=true", "-cp", configuration.classes, "T1Game",
                         "--port", String(server.port), "--attempt", attempt, "--nonce", nonce,
                         "--headless-regression"]
    let output = Pipe()
    process.standardOutput = output
    process.standardError = output
    do {
        try process.run()
    } catch {
        server.stop()
        fputs("HOST REGRESSION FAIL JVM launch: \(error)\n", stderr)
        return 1
    }
    session.bindLaunchedProcess(pid: process.processIdentifier) { [weak process] in process?.isRunning == true }
    process.waitUntilExit()
    let childOutput = String(data: output.fileHandleForReading.readDataToEndOfFile(), encoding: .utf8) ?? ""
    server.stop()
    print(childOutput, terminator: childOutput.hasSuffix("\n") ? "" : "\n")

    let metrics = session.metrics()
    let snapshot = session.snapshot()
    let foreground = SessionSnapshot(attempt: attempt, selection: "game", generation: 1, connected: true,
                                     confirmed: true, incarnation: "first", status: "")
    func mayReturn(attemptID: String = attempt, window: String = "first", generation: UInt64 = 2,
                   front: Int32 = 2, click: UInt64 = 100, now: UInt64 = 200) -> Bool {
        let request = SessionSnapshot(attempt: attempt, selection: "library", generation: 2, connected: true,
                                      confirmed: true, incarnation: "first", status: "")
        let current = SessionSnapshot(attempt: attemptID, selection: "library", generation: generation, connected: true,
                                      confirmed: true, incarnation: window, status: "")
        return request.canActivate(current: current, front: front, host: 1, game: 2, click: click, now: now)
    }
    let checks: [(Bool, String)] = [
        (process.terminationStatus == 0, "real JVM completed"),
        (foreground.canActivate(current: foreground, front: 1, host: 1, game: 2, click: 1, now: 2), "current host click accepted"),
        (!foreground.canActivate(current: snapshot, front: 1, host: 1, game: 2, click: 1, now: 2), "disconnect invalidates queued activation"),
        (mayReturn(), "current JVM click accepted"),
        (!mayReturn(front: 3), "blur cannot steal focus"),
        (!mayReturn(window: "next"), "recreated window invalidates queued activation"),
        (!mayReturn(attemptID: "other") && !mayReturn(generation: 3), "other attempt or generation rejected"),
        (!mayReturn(click: 0) && !mayReturn(click: 201) && !mayReturn(now: 750_000_101), "missing, future and expired yields rejected"),
        (childOutput.contains("JVM REGRESSION PASS"), "JVM assertions completed"),
        (metrics.rejectedIdentities >= 1, "wrong process identity rejected"),
        (metrics.acceptedSelections == 3, "exactly three current requests accepted"),
        (metrics.duplicateRequests >= 1, "retry deduplicated"),
        (activationLock.withLock { activations == ["game", "library"] }, "one activation per explicit click, none on missing yield or replay"),
        (metrics.staleMessages >= 5, "stale and out-of-order messages ignored"),
        (metrics.incarnationChanges >= 3, "recreation and reconnect rotate incarnation"),
        (metrics.disconnects >= 3, "disconnects observed"),
        (metrics.acknowledgements >= 4, "selection generations acknowledged"),
        (snapshot.selection == "game" && snapshot.generation == 4, "host selection and three JVM selections recovered")
    ]
    let failures = checks.filter { !$0.0 }.map { $0.1 }
    if !failures.isEmpty {
        fputs("HOST REGRESSION FAIL: \(failures.joined(separator: ", "))\n", stderr)
        fputs("metrics=\(metrics) snapshot=\(snapshot)\n", stderr)
        return 1
    }
    print("HOST REGRESSION PASS \(metrics)")
    return 0
}

// Only the headless fixture follows the host out. Real game windows stay independent.
private func runFabricRegression(_ config: Configuration, _ session: HostSession, _ server: HostServer,
                                 _ attempt: String, _ nonce: String, _ scenario: String) -> Int32 {
    guard ["connected", "wrongParent", "missingLibrary"].contains(scenario) else { return 2 }
    let parent = scenario == "wrongParent" ? getppid() : getpid()
    let library = URL(fileURLWithPath: CommandLine.arguments[0]).deletingLastPathComponent()
        .appendingPathComponent(scenario == "missingLibrary" ? "absent.dylib" : "libT1Activation.dylib")
    let process = Process()
    process.executableURL = URL(fileURLWithPath: config.java)
    process.arguments = ["-Djava.awt.headless=true", "--enable-native-access=ALL-UNNAMED",
                         "-Dt1.hostPID=\(parent)", "-Dt1.activation=\(library.path)",
                         "-Dt1.port=\(server.port)", "-Dt1.attempt=\(attempt)", "-Dt1.nonce=\(nonce)",
                         "-cp", config.classes, "kr.dimensions.t1.fabric.HeadlessNavigation"]
    let complete = DispatchSemaphore(value: 0)
    let returns: UInt64 = scenario == "connected" ? 1 : 0
    session.onSnapshot = { snapshot in
        if snapshot.confirmed && snapshot.generation == returns { complete.signal() }
    }
    do {
        try process.run()
    } catch {
        fputs("Fabric regression JVM launch failed\n", stderr)
        return 1
    }
    print("Fabric JVM pid=\(process.processIdentifier)")
    fflush(stdout)
    session.bindLaunchedProcess(pid: process.processIdentifier) { [weak process] in process?.isRunning == true }
    server.start()
    guard complete.wait(timeout: .now() + 8) == .success,
          session.metrics().acceptedSelections == Int(returns), process.isRunning else {
        if process.isRunning { process.terminate() }
        process.waitUntilExit()
        return 1
    }
    // Exit with the channel live so the child observes a real parent loss, not a synthetic message.
    return 0
}

#if T1_MINECRAFT
if CommandLine.arguments.dropFirst().elementsEqual(["--preflight"]) {
    do {
        try Minecraft().preflight()
        exit(0)
    } catch {
        fputs("Minecraft preflight failed: \(error)\n", stderr)
        exit(1)
    }
}
guard CommandLine.arguments.count == 1 else { exit(2) }
#endif
let configuration = Configuration.parse()
if configuration.regression {
    exit(runRegression(configuration: configuration))
} else {
    let application = NSApplication.shared
    application.setActivationPolicy(.regular)
    let delegate = ProbeDelegate(configuration: configuration)
    application.delegate = delegate
    withExtendedLifetime(delegate) { application.run() }
}
