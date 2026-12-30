import Foundation

struct Minecraft {
    private let resources: URL
    private let libraries: [String]

    init() throws {
        guard let resources = Bundle.main.resourceURL else { throw CocoaError(.fileNoSuchFile) }
        self.resources = resources
        let data = try String(contentsOf: resources.appendingPathComponent("classpath.txt"), encoding: .utf8)
        libraries = data.split(separator: "\n").map { resources.appendingPathComponent($0.description).path }
        guard !libraries.isEmpty, libraries.allSatisfy({ !$0.contains(":") && FileManager.default.isReadableFile(atPath: $0) }) else {
            throw CocoaError(.fileReadCorruptFile)
        }
    }

    private var java: URL { resources.appendingPathComponent("runtime/bin/java") }
    private var activation: URL { resources.appendingPathComponent("libT1Activation.dylib") }
    private var classpath: String { ([resources.appendingPathComponent("classes").path] + libraries).joined(separator: ":") }

    func process(input: FileHandle?, port: UInt16 = 0, attempt: String = "", nonce: String = "") throws -> Process {
        let fm = FileManager.default
        let game = fm.temporaryDirectory.appendingPathComponent("Dimensions-T1-\(UUID().uuidString)")
        let mods = game.appendingPathComponent("mods")
        let temp = game.appendingPathComponent("tmp")
        try fm.createDirectory(at: game, withIntermediateDirectories: false, attributes: [.posixPermissions: 0o700])
        try fm.createDirectory(at: temp, withIntermediateDirectories: false)
        try fm.copyItem(at: resources.appendingPathComponent("mods"), to: mods)
        let process = Process()
        process.executableURL = java
        process.currentDirectoryURL = game
        process.environment = ["HOME": game.path, "TMPDIR": temp.path, "PATH": "/usr/bin:/bin"]
        process.standardInput = input ?? FileHandle.nullDevice
        var args = ["-XstartOnFirstThread", "--enable-native-access=ALL-UNNAMED", "-Xmx2G",
                    "-XX:+UnlockDiagnosticVMOptions", "-XX:-UseBASE64Intrinsics",
                    "-Duser.home=\(game.path)", "-Djava.io.tmpdir=\(temp.path)",
                    "-Dorg.lwjgl.system.SharedLibraryExtractPath=\(temp.path)", "-Djna.tmpdir=\(temp.path)",
                    "-Dio.netty.native.workdir=\(temp.path)", "-DFabricMcEmu= net.minecraft.client.main.Main "]
        if input != nil {
            args += ["-Dt1.hostPID=\(getpid())", "-Dt1.port=\(port)", "-Dt1.attempt=\(attempt)",
                     "-Dt1.nonce=\(nonce)", "-Dt1.activation=\(activation.path)"]
            process.standardOutput = FileHandle.nullDevice
            process.standardError = FileHandle.nullDevice
        }
        args += ["-cp", classpath, "MinecraftBootstrap"]
        if input == nil {
            args.append("--preflight")
        } else {
            args += ["--version", "1.21.11", "--versionType", "release", "--gameDir", game.path,
                     "--assetsDir", resources.appendingPathComponent("assets").path,
                     "--assetIndex", "29", "--width", "980", "--height", "600"]
        }
        process.arguments = args
        return process
    }

    func preflight() throws {
        guard FileManager.default.isExecutableFile(atPath: java.path),
              FileManager.default.isReadableFile(atPath: activation.path) else { throw CocoaError(.fileNoSuchFile) }
        let child = try process(input: nil)
        defer { if let path = child.currentDirectoryURL { try? FileManager.default.removeItem(at: path) } }
        try child.run()
        child.waitUntilExit()
        guard child.terminationStatus == 0 else { throw CocoaError(.executableRuntimeMismatch) }
    }
}
