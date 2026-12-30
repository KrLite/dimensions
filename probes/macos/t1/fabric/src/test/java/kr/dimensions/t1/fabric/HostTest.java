package kr.dimensions.t1.fabric;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.concurrent.TimeUnit;
import java.util.regex.Pattern;
import org.junit.jupiter.api.condition.EnabledIfSystemProperty;
import org.junit.jupiter.api.io.TempDir;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.ValueSource;

import static org.junit.jupiter.api.Assertions.*;

@EnabledIfSystemProperty(named = "t1.host", matches = ".+")
final class HostTest {
    @ParameterizedTest
    @ValueSource(strings = {"connected", "wrongParent", "missingLibrary"})
    void swiftLaunchesComponentAndExits(String scenario, @TempDir Path dir) throws Exception {
        Path log = dir.resolve("host.log");
        var builder = new ProcessBuilder(System.getProperty("t1.host"), "--headless-regression",
                "--java", Path.of(System.getProperty("java.home"), "bin", "java").toString(),
                "--classes", System.getProperty("t1.component"));
        builder.environment().put("T1_FABRIC_REGRESSION", scenario);
        builder.redirectErrorStream(true).redirectOutput(log.toFile());
        Process host = builder.start();
        try {
            assertTrue(host.waitFor(12, TimeUnit.SECONDS), "Swift host timeout");
            assertEquals(0, host.exitValue(), "Swift handshake failed");
            var pid = Pattern.compile("Fabric JVM pid=(\\d+)").matcher(Files.readString(log));
            assertTrue(pid.find(), "Missing child PID");
            var child = ProcessHandle.of(Long.parseLong(pid.group(1)));
            if (child.isPresent()) child.get().onExit().get(5, TimeUnit.SECONDS);
            String output = Files.readString(log);
            assertEquals(scenario.equals("missingLibrary"), output.contains("Cooperative activation unavailable"),
                    "Unexpected JNI load result");
            assertTrue(output.contains("Fabric peer stopped after host exit"), "Child did not finish cleanly");
            assertFalse(Pattern.compile("(?i)nonce|[0-9a-f]{8}-[0-9a-f]{4}-").matcher(output).find(),
                    "Launch identifiers leaked into output");
        } finally {
            if (host.isAlive()) host.destroyForcibly().waitFor();
        }
    }
}
