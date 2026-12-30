package kr.dimensions.t1;

import java.io.*;
import java.net.InetAddress;
import java.net.Socket;
import java.nio.charset.StandardCharsets;
import java.util.UUID;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicLong;
import java.util.concurrent.atomic.AtomicReference;

/** UI-independent workspace session. Only the originating click can yield focus. */
public abstract class WorkspacePeer implements AutoCloseable {
    protected final int port;
    protected final String attempt;
    protected final String launchNonce;
    protected final long pid = ProcessHandle.current().pid();
    protected final AtomicReference<String> incarnation = new AtomicReference<>(newIncarnation());
    protected final AtomicLong generation = new AtomicLong(-1);
    protected final AtomicReference<String> selection = new AtomicReference<>("game");
    protected final AtomicBoolean confirmed = new AtomicBoolean(false);
    private final AtomicBoolean stopping = new AtomicBoolean(false);
    private record Click(String request, String window, long generation, long time) {}
    private final AtomicReference<Click> pendingClick = new AtomicReference<>();
    private final int hostPID = Integer.getInteger("t1.hostPID", -1);
    private volatile boolean bridge;

    private static native long parentActivationTime(int hostPID);
    private static native boolean yieldToParent(int hostPID, long click);

    private final Object outputLock = new Object();
    private volatile PrintWriter output;
    private volatile Socket socket;

    protected WorkspacePeer(int port, String attempt, String launchNonce) {
        this.port = port;
        this.attempt = attempt;
        this.launchNonce = launchNonce;
    }

    protected abstract void dispatch(Runnable task);
    protected abstract void setStatus(String text);
    protected abstract void setControls(boolean enabled);
    protected abstract void applySelection(String selected, long generation);
    protected abstract void beforeReturn();

    protected final void blur() { pendingClick.set(null); }
    protected final boolean hasBridge() { return bridge; }

    @Override public final void close() {
        stopping.set(true);
        closeSocket();
    }

    protected final void connect() {
        String library = System.getProperty("t1.activation");
        if (library != null && hostPID > 1) {
            try {
                System.load(library);
                bridge = parentActivationTime(hostPID) != 0;
            } catch (UnsatisfiedLinkError | SecurityException unavailable) {
                System.err.println("Cooperative activation unavailable; use the native windows.");
            }
        }
        Thread connector = new Thread(this::connectionLoop, "t1-game-connection");
        connector.setDaemon(true);
        connector.start();
    }

    protected final void propose(String target, boolean direct) {
        if (!confirmed.get() || pendingClick.get() != null) return;
        long base = generation.get();
        String request = UUID.randomUUID().toString();
        String window = incarnation.get();
        pendingClick.set(bridge && direct && !target.equals("game")
                ? new Click(request, window, base + 1, parentActivationTime(hostPID)) : null);
        send("SELECT", attempt, window, request, Long.toString(base), target);
        setStatus("Waiting for workspace confirmation…");
    }

    private void connectionLoop() {
        long delayMillis = 150;
        while (!stopping.get()) {
            try (Socket active = new Socket(InetAddress.getLoopbackAddress(), port)) {
                active.setTcpNoDelay(true);
                socket = active;
                generation.set(-1);
                confirmed.set(false);
                setControls(false);
                setStatus("Confirming attempt and process identity…");
                PrintWriter writer = new PrintWriter(new OutputStreamWriter(active.getOutputStream(), StandardCharsets.UTF_8), true);
                synchronized (outputLock) { output = writer; }
                sendHello();
                readMessages(active);
                delayMillis = 150;
            } catch (IOException error) {
                setStatus("Workspace unavailable; game remains usable. Retrying…");
            } finally {
                synchronized (outputLock) { output = null; }
                pendingClick.set(null);
                socket = null;
                incarnation.set(newIncarnation());
                confirmed.set(false);
                setControls(false);
            }
            if (!stopping.get()) {
                try { Thread.sleep(delayMillis); } catch (InterruptedException ignored) { Thread.currentThread().interrupt(); }
                delayMillis = Math.min(delayMillis * 2, 2_000);
                generation.set(-1);
            }
        }
    }

    private void readMessages(Socket active) throws IOException {
        try (BufferedReader reader = new BufferedReader(new InputStreamReader(active.getInputStream(), StandardCharsets.UTF_8))) {
            String line;
            while ((line = reader.readLine()) != null && !stopping.get()) {
                String message = line;
                dispatch(() -> handle(message));
            }
        }
    }

    protected final void handle(String line) {
        String[] fields = line.split("\\t", -1);
        if (fields.length < 1) return;
        if (fields[0].equals("STATE") && fields.length == 7) {
            if (!fields[1].equals(attempt) || !fields[2].equals(incarnation.get())) return;
            long incoming;
            try { incoming = Long.parseLong(fields[3]); } catch (NumberFormatException ignored) { return; }
            long current = generation.get();
            if (incoming < current || socket == null) return;
            if (incoming > current) {
                generation.set(incoming);
                selection.set(fields[4]);
                applySelection(fields[4], incoming);
            }
            confirmed.set(true);
            setControls(true);
            setStatus("Connected to workspace, window " + shortId(incarnation.get()));
            Click click = pendingClick.getAndSet(null);
            if (click != null && click.request.equals(fields[5]) && click.window.equals(fields[2])
                    && incoming == click.generation && incoming > current && !fields[4].equals("game")
                    && confirmed.get() && yieldToParent(hostPID, click.time)) {
                beforeReturn();
                send("ACK", attempt, fields[2], fields[3], Long.toString(click.time));
            } else {
                send("ACK", attempt, fields[2], fields[3]);
            }
        } else if (fields[0].equals("REJECT") && fields.length >= 2) {
            setStatus("Control disabled: " + fields[1] + ". Game remains usable.");
            closeSocket();
        }
    }

    protected final void sendHello() {
        send("HELLO", attempt, Long.toString(pid), launchNonce, incarnation.get());
    }

    private void send(String... fields) {
        String line = String.join("\t", fields);
        synchronized (outputLock) {
            if (output != null) output.println(line);
        }
    }

    protected final void rotateIncarnation() {
        pendingClick.set(null);
        incarnation.set(newIncarnation());
        generation.set(-1);
        confirmed.set(false);
        setControls(false);
    }

    protected final void closeSocket() {
        Socket active = socket;
        if (active != null) {
            try { active.close(); } catch (IOException ignored) {}
        }
    }

    protected final String shortAttempt() { return shortId(attempt); }
    protected static String shortId(String value) { return value.substring(0, Math.min(8, value.length())); }
    protected static String newIncarnation() { return UUID.randomUUID().toString(); }

    public record Arguments(int port, String attempt, String nonce, boolean headlessRegression) {
        public static Arguments parse(String[] args) {
            int port = -1;
            String attempt = null;
            String nonce = null;
            boolean headless = false;
            for (int index = 0; index < args.length; index++) {
                switch (args[index]) {
                    case "--port" -> port = Integer.parseInt(args[++index]);
                    case "--attempt" -> attempt = args[++index];
                    case "--nonce" -> nonce = args[++index];
                    case "--headless-regression" -> headless = true;
                    default -> throw new IllegalArgumentException("Unknown argument: " + args[index]);
                }
            }
            if (port < 1 || attempt == null || nonce == null) throw new IllegalArgumentException("Missing protocol arguments");
            return new Arguments(port, attempt, nonce, headless);
        }
    }
}
