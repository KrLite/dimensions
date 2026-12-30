import AppKit
import Foundation

struct Configuration {
    let java: String
    let classes: String
    let regression: Bool

    static func parse() -> Configuration {
        var java: String?
        var classes: String?
        var regression = false
        let arguments = CommandLine.arguments
        var index = 1
        while index < arguments.count {
            switch arguments[index] {
            case "--java": index += 1; java = arguments[index]
            case "--classes": index += 1; classes = arguments[index]
            case "--headless-regression": regression = true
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
            regression: regression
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
        session.onExplicitPeerSelection = { [weak self] request in
            DispatchQueue.main.async { self?.activateExplicitSelection(request) }
        }
        server.start()
        do {
            gameProcess = try launchGame(regression: false)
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
        }
        render(session.snapshot())
        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: false)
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
        window.title = "Dimensions T1 Native Host"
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
        let contentLabel = NSTextField(wrappingLabelWithString: "Select Game to switch to the JVM. Choose Home or Library there to return.")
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

    private func activateExplicitSelection(_ request: SessionSnapshot) {
        guard let gameProcess, gameProcess.isRunning,
              let front = NSWorkspace.shared.frontmostApplication?.processIdentifier,
              request.canActivate(current: session.snapshot(), front: front,
                host: NSRunningApplication.current.processIdentifier, game: gameProcess.processIdentifier)
        else { return }
        let destination = request.selection == "game"
            ? NSRunningApplication(processIdentifier: gameProcess.processIdentifier)
            : NSRunningApplication.current
        if destination?.activate(options: []) != true {
            statusLabel.stringValue = "Activation declined. The native windows remain available."
        }
    }

    private func launchGame(regression: Bool) throws -> Process {
        guard FileManager.default.isExecutableFile(atPath: configuration.java) else {
            throw NSError(domain: "T1Probe", code: 1, userInfo: [NSLocalizedDescriptionKey: "Java executable not found at \(configuration.java)"])
        }
        let process = Process()
        process.executableURL = URL(fileURLWithPath: configuration.java)
        var arguments = ["-cp", configuration.classes, "T1Game", "--port", String(server.port), "--attempt", attempt, "--nonce", nonce]
        if regression {
            arguments.insert("-Djava.awt.headless=true", at: 0)
            arguments.append("--headless-regression")
        }
        process.arguments = arguments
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
    let foreground = SessionSnapshot(selection: "game", generation: 1, connected: true, confirmed: true,
                                     incarnation: "first", status: "")
    let rebuilt = SessionSnapshot(selection: "game", generation: 1, connected: true, confirmed: true,
                                  incarnation: "next", status: "")
    let checks: [(Bool, String)] = [
        (process.terminationStatus == 0, "real JVM completed"),
        (foreground.canActivate(current: foreground, front: 1, host: 1, game: 2), "current click accepted"),
        (!foreground.canActivate(current: foreground, front: 3, host: 1, game: 2), "blur cannot steal focus"),
        (!foreground.canActivate(current: rebuilt, front: 1, host: 1, game: 2), "recreated window invalidates queued activation"),
        (!foreground.canActivate(current: snapshot, front: 1, host: 1, game: 2), "disconnect invalidates queued activation"),
        (childOutput.contains("JVM REGRESSION PASS"), "JVM assertions completed"),
        (metrics.rejectedIdentities >= 1, "wrong process identity rejected"),
        (metrics.acceptedSelections == 3, "exactly three current requests accepted"),
        (metrics.duplicateRequests >= 1, "retry deduplicated"),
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

let configuration = Configuration.parse()
if configuration.regression {
    exit(runRegression(configuration: configuration))
} else {
    let application = NSApplication.shared
    application.setActivationPolicy(.regular)
    let delegate = ProbeDelegate(configuration: configuration)
    application.delegate = delegate
    application.run()
}
