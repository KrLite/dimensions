import Foundation
import Darwin

struct SessionSnapshot {
    let attempt: String
    let selection: String
    let generation: UInt64
    let connected: Bool
    let confirmed: Bool
    let incarnation: String?
    let status: String

    // A delayed acknowledgment cannot bring a background app forward.
    func canActivate(current: SessionSnapshot, front: Int32, host: Int32, game: Int32,
                     click: UInt64, now: UInt64) -> Bool {
        click > 0 && click <= now && now - click <= 750_000_000 && attempt == current.attempt
            && confirmed && current.confirmed && current.connected && generation == current.generation
            && selection == current.selection && incarnation == current.incarnation
            && front == (selection == "game" ? host : game)
    }
}

struct SessionMetrics {
    var rejectedIdentities = 0
    var acceptedSelections = 0
    var duplicateRequests = 0
    var staleMessages = 0
    var incarnationChanges = 0
    var disconnects = 0
    var acknowledgements = 0
}

private struct RequestResult {
    let generation: UInt64
    let selection: String
}

final class LineSocket: @unchecked Sendable {
    private let lock = NSLock()
    private var descriptor: Int32
    private var buffered = Data()

    init(descriptor: Int32) {
        self.descriptor = descriptor
        var enabled: Int32 = 1
        setsockopt(descriptor, SOL_SOCKET, SO_NOSIGPIPE, &enabled, socklen_t(MemoryLayout.size(ofValue: enabled)))
    }

    func readLine() -> String? {
        while true {
            if let newline = buffered.firstIndex(of: 10) {
                let lineData = buffered[..<newline]
                buffered.removeSubrange(...newline)
                return String(data: lineData, encoding: .utf8)
            }
            var bytes = [UInt8](repeating: 0, count: 2048)
            let count = bytes.withUnsafeMutableBytes { pointer in
                recv(currentDescriptor(), pointer.baseAddress, pointer.count, 0)
            }
            if count <= 0 { return nil }
            buffered.append(bytes, count: count)
            if buffered.count > 65_536 { return nil }
        }
    }

    @discardableResult
    func send(_ fields: [String]) -> Bool {
        let invalid = fields.contains { $0.contains("\t") || $0.contains("\n") || $0.contains("\r") }
        guard !invalid, let data = (fields.joined(separator: "\t") + "\n").data(using: .utf8) else { return false }
        return lock.withLock {
            guard descriptor >= 0 else { return false }
            return data.withUnsafeBytes { pointer in
                var sent = 0
                while sent < pointer.count {
                    let result = Darwin.send(descriptor, pointer.baseAddress!.advanced(by: sent), pointer.count - sent, 0)
                    if result <= 0 { return false }
                    sent += result
                }
                return true
            }
        }
    }

    func close() {
        lock.withLock {
            if descriptor >= 0 {
                shutdown(descriptor, SHUT_RDWR)
                Darwin.close(descriptor)
                descriptor = -1
            }
        }
    }

    private func currentDescriptor() -> Int32 {
        lock.withLock { descriptor }
    }
}

final class HostSession: @unchecked Sendable {
    private let lock = NSLock()
    private let attempt: String
    private let launchNonce: String
    private var expectedPID: Int32 = -1
    private var processIsRunning: () -> Bool = { false }
    private var channel: LineSocket?
    private var incarnation: String?
    private var retiredIncarnations = Set<String>()
    private var generation: UInt64 = 0
    private var selection = "home"
    private var workspacePage = "home"
    private var connected = false
    private var acknowledged = false
    private var requests: [String: RequestResult] = [:]
    private var pendingActivation: (generation: UInt64, hostClick: UInt64?)?
    private var counters = SessionMetrics()

    var onSnapshot: ((SessionSnapshot) -> Void)?
    var onExplicitPeerSelection: ((SessionSnapshot, UInt64) -> Void)?

    init(attempt: String, launchNonce: String) {
        self.attempt = attempt
        self.launchNonce = launchNonce
    }

    func bindLaunchedProcess(pid: Int32, isRunning: @escaping () -> Bool) {
        lock.withLock {
            expectedPID = pid
            processIsRunning = isRunning
        }
        publish()
    }

    func handle(_ line: String, from peer: LineSocket) {
        let fields = line.split(separator: "\t", omittingEmptySubsequences: false).map(String.init)
        guard let command = fields.first else { return }
        switch command {
        case "HELLO": handleHello(fields, peer: peer)
        case "ACK": handleAcknowledgement(fields, peer: peer)
        case "SELECT": handleSelection(fields, peer: peer)
        default:
            lock.withLock { counters.staleMessages += 1 }
        }
    }

    func connectionClosed(_ peer: LineSocket) {
        var changed = false
        lock.withLock {
            if channel === peer {
                channel = nil
                connected = false
                acknowledged = false
                pendingActivation = nil
                counters.disconnects += 1
                changed = true
            }
        }
        if changed { publish() }
    }

    @discardableResult
    func selectFromHost(_ target: String) -> Bool {
        guard Self.validSelections.contains(target) else { return false }
        let click = clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW)
        var outbound: (LineSocket, [String])?
        var activate: SessionSnapshot?
        var accepted = false
        lock.withLock {
            if target == "game" && !(connected && acknowledged && processIsRunning()) { return }
            accepted = true
            if selection == target {
                if target == "game" { activate = makeSnapshot() }
                return
            }
            selection = target
            if target != "game" { workspacePage = target }
            generation += 1
            if connected, let channel, let incarnation {
                acknowledged = false
                let request = "host-" + UUID().uuidString
                outbound = (channel, stateFields(incarnation: incarnation, request: request))
                pendingActivation = target == "game" ? (generation, click) : nil
            }
        }
        if let outbound { _ = outbound.0.send(outbound.1) }
        publish()
        if let activate { onExplicitPeerSelection?(activate, click) }
        return accepted
    }

    func snapshot() -> SessionSnapshot {
        lock.withLock { makeSnapshot() }
    }

    func metrics() -> SessionMetrics {
        lock.withLock { counters }
    }

    private func handleHello(_ fields: [String], peer: LineSocket) {
        guard fields.count == 5, let claimedPID = Int32(fields[2]) else {
            reject(peer, reason: "malformed identity")
            return
        }
        var response: [String]?
        var rejectReason: String?
        lock.withLock {
            guard fields[1] == attempt else { rejectReason = "attempt mismatch"; return }
            guard claimedPID == expectedPID, fields[3] == launchNonce, processIsRunning() else {
                rejectReason = "process identity mismatch"
                return
            }
            let nextIncarnation = fields[4]
            guard !nextIncarnation.isEmpty, !retiredIncarnations.contains(nextIncarnation) else {
                rejectReason = "retired incarnation"
                return
            }
            if let old = incarnation, old != nextIncarnation {
                retiredIncarnations.insert(old)
                counters.incarnationChanges += 1
            }
            incarnation = nextIncarnation
            channel = peer
            connected = true
            acknowledged = false
            pendingActivation = nil
            response = stateFields(incarnation: nextIncarnation, request: "-")
        }
        if let rejectReason {
            reject(peer, reason: rejectReason)
            return
        }
        if let response { _ = peer.send(response) }
        publish()
    }

    private func handleAcknowledgement(_ fields: [String], peer: LineSocket) {
        guard fields.count == 4 || fields.count == 5, let incoming = UInt64(fields[3]) else { return }
        let yieldedClick = fields.count == 5 ? UInt64(fields[4]) : nil
        var activate: (SessionSnapshot, UInt64)?
        lock.withLock {
            guard channel === peer, connected, fields[1] == attempt,
                  fields[2] == incarnation, incoming == generation else {
                counters.staleMessages += 1
                return
            }
            acknowledged = true
            counters.acknowledgements += 1
            if let pendingActivation, pendingActivation.generation == incoming {
                self.pendingActivation = nil
                if let click = pendingActivation.hostClick ?? yieldedClick {
                    activate = (makeSnapshot(), click)
                }
            }
        }
        publish()
        if let activate { onExplicitPeerSelection?(activate.0, activate.1) }
    }

    private func handleSelection(_ fields: [String], peer: LineSocket) {
        guard fields.count == 6, let base = UInt64(fields[4]),
              fields[5] == "return" || Self.validSelections.contains(fields[5]) else {
            lock.withLock { counters.staleMessages += 1 }
            return
        }
        var response: [String]?
        lock.withLock {
            guard channel === peer, connected, fields[1] == attempt else {
                counters.staleMessages += 1
                return
            }
            guard fields[2] == incarnation, let currentIncarnation = incarnation else {
                counters.staleMessages += 1
                if let incarnation { response = stateFields(incarnation: incarnation, request: "-") }
                return
            }
            let requestKey = currentIncarnation + ":" + fields[3]
            if let previous = requests[requestKey] {
                counters.duplicateRequests += 1
                response = stateFields(incarnation: currentIncarnation, request: fields[3], override: previous)
                return
            }
            guard acknowledged, base == generation else {
                counters.staleMessages += 1
                response = stateFields(incarnation: currentIncarnation, request: "-")
                return
            }
            selection = fields[5] == "return" ? workspacePage : fields[5]
            if selection != "game" { workspacePage = selection }
            generation += 1
            acknowledged = false
            counters.acceptedSelections += 1
            let result = RequestResult(generation: generation, selection: selection)
            requests[requestKey] = result
            if requests.count > 128 { requests.removeValue(forKey: requests.keys.first!) }
            response = stateFields(incarnation: currentIncarnation, request: fields[3])
            pendingActivation = selection == "game" ? nil : (generation, nil)
        }
        if let response { _ = peer.send(response) }
        publish()
    }

    private func reject(_ peer: LineSocket, reason: String) {
        lock.withLock { counters.rejectedIdentities += 1 }
        _ = peer.send(["REJECT", reason])
        peer.close()
        publish()
    }

    private func stateFields(incarnation: String, request: String, override: RequestResult? = nil) -> [String] {
        let stateGeneration = override?.generation ?? generation
        let stateSelection = override?.selection ?? selection
        return ["STATE", attempt, incarnation, String(stateGeneration), stateSelection, request, "confirmed"]
    }

    private func publish() {
        let callback = onSnapshot
        let value = snapshot()
        callback?(value)
    }

    private func makeSnapshot() -> SessionSnapshot {
        let identity = incarnation.map { String($0.prefix(8)) } ?? "none"
        let status: String
        if !connected {
            status = "Connection unconfirmed — native game remains independent"
        } else if !acknowledged {
            status = "Waiting for both ends to acknowledge generation \(generation)"
        } else {
            status = "Connected to game window \(identity)"
        }
        return SessionSnapshot(attempt: attempt, selection: selection, generation: generation, connected: connected,
                               confirmed: connected && acknowledged, incarnation: incarnation, status: status)
    }

    private static let validSelections = Set(["home", "library", "game"])
}

final class HostServer: @unchecked Sendable {
    let port: UInt16
    private let session: HostSession
    private let lock = NSLock()
    private var listener: Int32
    private var activePeer: LineSocket?
    private var stopped = false
    private var thread: Thread?

    init(session: HostSession) throws {
        self.session = session
        let opened = try Self.openListener()
        listener = opened.descriptor
        port = opened.port
    }

    private static func openListener() throws -> (descriptor: Int32, port: UInt16) {
        let descriptor = Darwin.socket(AF_INET, SOCK_STREAM, 0)
        guard descriptor >= 0 else { throw POSIXError(.EIO) }
        var enabled: Int32 = 1
        setsockopt(descriptor, SOL_SOCKET, SO_REUSEADDR, &enabled, socklen_t(MemoryLayout.size(ofValue: enabled)))
        var address = sockaddr_in()
        address.sin_len = UInt8(MemoryLayout<sockaddr_in>.size)
        address.sin_family = sa_family_t(AF_INET)
        address.sin_port = 0
        address.sin_addr = in_addr(s_addr: inet_addr("127.0.0.1"))
        let bindResult = withUnsafePointer(to: &address) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { Darwin.bind(descriptor, $0, socklen_t(MemoryLayout<sockaddr_in>.size)) }
        }
        guard bindResult == 0, Darwin.listen(descriptor, 4) == 0 else {
            Darwin.close(descriptor)
            throw POSIXError(.EADDRINUSE)
        }
        var bound = sockaddr_in()
        var length = socklen_t(MemoryLayout<sockaddr_in>.size)
        withUnsafeMutablePointer(to: &bound) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { _ = getsockname(descriptor, $0, &length) }
        }
        return (descriptor, UInt16(bigEndian: bound.sin_port))
    }

    func start() {
        let worker = Thread { [weak self] in self?.acceptLoop() }
        worker.name = "t1-native-protocol"
        thread = worker
        worker.start()
    }

    func stop() {
        let descriptor = lock.withLock { () -> Int32 in
            stopped = true
            activePeer?.close()
            let value = listener
            listener = -1
            return value
        }
        if descriptor >= 0 {
            shutdown(descriptor, SHUT_RDWR)
            Darwin.close(descriptor)
        }
    }

    private func acceptLoop() {
        while true {
            let descriptor = lock.withLock { listener }
            if descriptor < 0 { return }
            let accepted = Darwin.accept(descriptor, nil, nil)
            if accepted < 0 {
                if lock.withLock({ stopped }) { return }
                continue
            }
            let peer = LineSocket(descriptor: accepted)
            guard lock.withLock({
                if stopped { return false }
                activePeer = peer
                return true
            }) else { peer.close(); return }
            while let line = peer.readLine() { session.handle(line, from: peer) }
            session.connectionClosed(peer)
            lock.withLock { activePeer = nil }
            peer.close()
        }
    }
}
