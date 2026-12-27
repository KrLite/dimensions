import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;

/** Keeps the Minecraft access token out of the Java process arguments and environment. */
public final class AuthenticatedLaunch {
    private static final int MAX_TOKEN_BYTES = 16 * 1024;

    private AuthenticatedLaunch() {}

    public static void main(String[] arguments) throws Throwable {
        if (arguments.length < 1) {
            throw new IllegalArgumentException("Missing Minecraft main class");
        }

        if (arguments[0].equals("--wait-for-launcher")) {
            // Windows: do not enter Minecraft until both child leases and the
            // reconnect record are published. EOF means the launcher exited.
            if (System.in.read() != 1) throw new IllegalStateException("Launch cancelled");
            arguments = Arrays.copyOfRange(arguments, 1, arguments.length);
            if (arguments.length > 1 && arguments[1].equals("--demo")) {
                invoke(arguments[0], Arrays.copyOfRange(arguments, 1, arguments.length));
                return;
            }
        }

        byte[] tokenBytes = System.in.readNBytes(MAX_TOKEN_BYTES + 1);
        if (tokenBytes.length == 0 || tokenBytes.length > MAX_TOKEN_BYTES) {
            Arrays.fill(tokenBytes, (byte) 0);
            throw new IllegalArgumentException("Invalid authentication input");
        }

        String token = new String(tokenBytes, StandardCharsets.UTF_8);
        Arrays.fill(tokenBytes, (byte) 0);
        if (token.isEmpty() || token.chars().anyMatch(character -> character <= 0x20 || character == 0x7f)) {
            throw new IllegalArgumentException("Invalid authentication input");
        }

        String mainClass = arguments[0];
        String[] gameArguments = Arrays.copyOfRange(arguments, 1, arguments.length + 2);
        gameArguments[gameArguments.length - 2] = "--accessToken";
        gameArguments[gameArguments.length - 1] = token;
        invoke(mainClass, gameArguments);
    }

    private static void invoke(String mainClass, String[] gameArguments) throws Throwable {

        try {
            Class<?> target = Class.forName(mainClass);
            Method main = target.getMethod("main", String[].class);
            main.invoke(null, (Object) gameArguments);
        } catch (InvocationTargetException failure) {
            throw failure.getCause();
        }
    }
}
