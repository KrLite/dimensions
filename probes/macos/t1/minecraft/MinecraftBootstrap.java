import java.io.EOFException;
import java.io.IOException;
import java.util.ArrayList;
import java.util.List;

/** Read the public profile header without buffering any part of the subsequent game grant. */
public final class MinecraftBootstrap {
    private static final String MAIN = "net.fabricmc.loader.impl.launch.knot.KnotClient";

    private static String field(int limit) throws IOException {
        StringBuilder result = new StringBuilder();
        while (result.length() <= limit) {
            int value = System.in.read();
            if (value == '\n' && !result.isEmpty()) return result.toString();
            if (value < 33 || value > 126) break;
            result.append((char) value);
        }
        throw new EOFException("Invalid launch profile");
    }

    public static void main(String[] args) throws Throwable {
        if (Runtime.version().feature() != 21) throw new IllegalStateException("Java 21 required");
        if (args.length == 1 && args[0].equals("--preflight")) {
            for (String name : List.of(MAIN, "net.minecraft.client.main.Main", "org.lwjgl.glfw.GLFW",
                    "org.spongepowered.asm.launch.MixinBootstrap", "AuthenticatedLaunch")) {
                Class.forName(name, false, MinecraftBootstrap.class.getClassLoader());
            }
            System.out.println("Java 21, Fabric Knot, Minecraft client, GLFW, Mixin and launch wrapper ready");
            return;
        }
        var game = new ArrayList<>(List.of(MAIN, "--username", field(16), "--uuid", field(32)));
        if (!Boolean.getBoolean("t1.local")) {
            game.addAll(List.of("--clientId", field(36)));
        }
        game.addAll(List.of("--userType", "msa"));
        game.addAll(List.of(args));
        AuthenticatedLaunch.main(game.toArray(String[]::new));
    }
}
