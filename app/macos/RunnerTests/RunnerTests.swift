import Foundation
import Testing

struct RunnerTests {
  @Test func packagedApplication() throws {
    let app = Bundle.main
    #expect(app.bundleIdentifier == "dev.krlite.dimensions")
    #expect(app.bundleURL.lastPathComponent == "Dimensions.app")
    let executable = try #require(app.executableURL)
    #expect(executable.lastPathComponent == "Dimensions")
    #expect(FileManager.default.isExecutableFile(atPath: executable.path))
  }
}
