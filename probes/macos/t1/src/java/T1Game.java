import javax.swing.*;
import javax.swing.border.EmptyBorder;
import java.awt.*;
import java.awt.event.InputEvent;
import java.awt.event.WindowAdapter;
import java.awt.event.WindowEvent;
import java.io.*;
import java.net.InetAddress;
import java.net.Socket;
import java.nio.charset.StandardCharsets;
import java.util.UUID;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicLong;
import java.util.concurrent.atomic.AtomicReference;

/** A separate JVM-side stand-in for a game using only supported in-process UI hooks. */
public final class T1Game {
    private final int port;
    private final String attempt;
    private final String launchNonce;
    private final long pid = ProcessHandle.current().pid();
    private final AtomicReference<String> incarnation = new AtomicReference<>(newIncarnation());
    private final AtomicLong generation = new AtomicLong(-1);
    private final AtomicReference<String> selection = new AtomicReference<>("game");
    private final AtomicBoolean confirmed = new AtomicBoolean(false);
    private final AtomicBoolean stopping = new AtomicBoolean(false);
    private record Click(String request, String window, long generation, long time) {}
    private final AtomicReference<Click> pendingClick = new AtomicReference<>();
    private final int hostPID = Integer.getInteger("t1.hostPID", -1);
    private boolean bridge;

    private static native long activationTime();
    private static native boolean yieldToParent(int hostPID, long click);

    private final Object outputLock = new Object();
    private volatile PrintWriter output;
    private volatile Socket socket;

    private JFrame frame;
    private final AtomicLong clicks = new AtomicLong();
    private final JLabel status = new JLabel("Connecting to native workspace…");
    private final JLabel generationLabel = new JLabel("Selection generation: unconfirmed");
    private final JPanel gameSurface = new JPanel(new BorderLayout());
    private final JToggleButton home = tab("Home", "home");
    private final JToggleButton library = tab("Library", "library");
    private final JToggleButton game = tab("Game", "game");

    private T1Game(int port, String attempt, String launchNonce) {
        this.port = port;
        this.attempt = attempt;
        this.launchNonce = launchNonce;
    }

    public static void main(String[] args) throws Exception {
        Arguments arguments = Arguments.parse(args);
        T1Game probe = new T1Game(arguments.port, arguments.attempt, arguments.nonce);
        if (arguments.headlessRegression) {
            probe.runRegression();
        } else {
            probe.runGui();
        }
    }

    private void runGui() throws Exception {
        String library = System.getProperty("t1.activation");
        if (library != null && hostPID > 1) {
            try {
                System.load(library);
                bridge = activationTime() != 0;
            } catch (UnsatisfiedLinkError | SecurityException unavailable) {
                System.err.println("Cooperative activation unavailable; use the native windows.");
            }
        }
        SwingUtilities.invokeAndWait(this::createWindow);
        Thread connector = new Thread(this::connectionLoop, "t1-game-connection");
        connector.setDaemon(true);
        connector.start();
    }

    private void createWindow() {
        frame = new JFrame("T1 JVM Game — " + shortAttempt());
        frame.setDefaultCloseOperation(WindowConstants.DISPOSE_ON_CLOSE);
        frame.addWindowListener(new WindowAdapter() {
            @Override public void windowClosed(WindowEvent event) {
                if (event.getWindow() != frame) return;
                stopping.set(true);
                closeSocket();
            }
        });

        frame.addWindowFocusListener(new WindowAdapter() {
            @Override public void windowLostFocus(WindowEvent event) {
                pendingClick.set(null);
            }
        });
        JPanel root = new JPanel(new BorderLayout(0, 12));
        root.setBorder(new EmptyBorder(12, 12, 12, 12));
        JPanel tabs = new JPanel(new FlowLayout(FlowLayout.LEFT, 6, 0));
        ButtonGroup group = new ButtonGroup();
        for (JToggleButton button : new JToggleButton[]{home, library, game}) {
            group.add(button);
            tabs.add(button);
        }
        JButton reconnect = new JButton("Reconnect");
        reconnect.addActionListener(event -> {
            rotateIncarnation();
            closeSocket();
        });
        JButton recreate = new JButton("Recreate game window");
        recreate.addActionListener(event -> recreateWindow());
        tabs.add(Box.createHorizontalStrut(12));
        tabs.add(reconnect);
        tabs.add(recreate);
        root.add(tabs, BorderLayout.NORTH);

        gameSurface.setBackground(new Color(29, 34, 43));
        JLabel canvas = new JLabel("JVM surface", SwingConstants.CENTER);
        canvas.setForeground(new Color(225, 231, 239));
        canvas.setFont(canvas.getFont().deriveFont(Font.BOLD, 18f));
        JButton action = new JButton("Game input test: " + clicks.get());
        action.addActionListener(event -> action.setText("Game input test: " + clicks.incrementAndGet()));
        JPanel actionRow = new JPanel();
        actionRow.setOpaque(false);
        actionRow.add(action);
        gameSurface.add(canvas, BorderLayout.CENTER);
        gameSurface.add(actionRow, BorderLayout.SOUTH);
        root.add(gameSurface, BorderLayout.CENTER);

        JPanel footer = new JPanel(new GridLayout(2, 1, 0, 2));
        footer.add(status);
        footer.add(generationLabel);
        root.add(footer, BorderLayout.SOUTH);
        frame.setContentPane(root);
        frame.setMinimumSize(new Dimension(760, 460));
        frame.setSize(860, 520);
        frame.setLocationByPlatform(true);
        applySelection(selection.get(), generation.get());
        frame.setAutoRequestFocus(false);
        frame.setVisible(true);
    }

    private void recreateWindow() {
        JFrame old = frame;
        rotateIncarnation();
        if (old != null) {
            frame = null;
            old.dispose();
        }
        createWindow();
        sendHello();
    }

    private JToggleButton tab(String title, String value) {
        JToggleButton button = new JToggleButton(title);
        button.setEnabled(false);
        button.addActionListener(event -> propose(value));
        return button;
    }

    private void propose(String target) {
        if (!confirmed.get()) return;
        long base = generation.get();
        String request = UUID.randomUUID().toString();
        String window = incarnation.get();
        boolean direct = EventQueue.getCurrentEvent() instanceof InputEvent;
        pendingClick.set(bridge && direct && frame.isFocused() && !target.equals("game")
                ? new Click(request, window, base + 1, activationTime()) : null);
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
                confirmed.set(false);
                setControls(false);
            }
            if (!stopping.get()) {
                try { Thread.sleep(delayMillis); } catch (InterruptedException ignored) { Thread.currentThread().interrupt(); }
                delayMillis = Math.min(delayMillis * 2, 2_000);
                rotateIncarnation();
            }
        }
    }

    private void readMessages(Socket active) throws IOException {
        try (BufferedReader reader = new BufferedReader(new InputStreamReader(active.getInputStream(), StandardCharsets.UTF_8))) {
            String line;
            while ((line = reader.readLine()) != null && !stopping.get()) {
                handle(line);
            }
        }
    }

    private void handle(String line) {
        String[] fields = line.split("\\t", -1);
        if (fields.length < 1) return;
        if (fields[0].equals("STATE") && fields.length == 7) {
            if (!fields[1].equals(attempt) || !fields[2].equals(incarnation.get())) return;
            long incoming;
            try { incoming = Long.parseLong(fields[3]); } catch (NumberFormatException ignored) { return; }
            long current = generation.get();
            if (incoming < current) return;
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
                    && yieldToParent(hostPID, click.time)) {
                send("ACK", attempt, fields[2], fields[3], Long.toString(click.time));
            } else {
                send("ACK", attempt, fields[2], fields[3]);
            }
        } else if (fields[0].equals("REJECT") && fields.length >= 2) {
            setStatus("Control disabled: " + fields[1] + ". Game remains usable.");
            closeSocket();
        }
    }

    private void applySelection(String selected, long selectedGeneration) {
        SwingUtilities.invokeLater(() -> {
            home.setSelected(selected.equals("home"));
            library.setSelected(selected.equals("library"));
            game.setSelected(selected.equals("game"));
            generationLabel.setText("Selection generation: " + (selectedGeneration < 0 ? "unconfirmed" : selectedGeneration));
        });
    }

    private void setControls(boolean enabled) {
        SwingUtilities.invokeLater(() -> {
            home.setEnabled(enabled);
            library.setEnabled(enabled);
            game.setEnabled(enabled);
        });
    }

    private void setStatus(String text) {
        SwingUtilities.invokeLater(() -> status.setText(text));
    }

    private void sendHello() {
        send("HELLO", attempt, Long.toString(pid), launchNonce, incarnation.get());
    }

    private void send(String... fields) {
        String line = String.join("\t", fields);
        synchronized (outputLock) {
            if (output != null) output.println(line);
        }
    }

    private void rotateIncarnation() {
        pendingClick.set(null);
        incarnation.set(newIncarnation());
        generation.set(-1);
        confirmed.set(false);
        setControls(false);
    }

    private void closeSocket() {
        Socket active = socket;
        if (active != null) {
            try { active.close(); } catch (IOException ignored) {}
        }
    }

    private String shortAttempt() { return shortId(attempt); }
    private static String shortId(String value) { return value.substring(0, Math.min(8, value.length())); }
    private static String newIncarnation() { return UUID.randomUUID().toString(); }

    // Uses the same real JVM and wire protocol, but never creates a GUI.
    private void runRegression() throws Exception {
        regressionClientOrdering();
        regressionRejectedIdentity();
        long generation = 0;
        String first = newIncarnation();
        try (TestPeer peer = TestPeer.connect(port)) {
            peer.send("HELLO", attempt, Long.toString(pid), launchNonce, first);
            State state = peer.readState(first);
            require(state.generation == generation, "initial generation");
            peer.ack(attempt, first, generation);
            state = peer.readState(first);
            generation++;
            require(state.generation == generation && state.selection.equals("game"), "host-to-JVM selection");
            peer.ack(attempt, first, generation);

            peer.send("SELECT", attempt, first, "request-1", Long.toString(generation), "library");
            state = peer.readState(first);
            generation++;
            require(state.generation == generation && state.selection.equals("library"), "game selection accepted");
            // Exercise the wire handshake without loading AppKit in the headless JVM.
            peer.send("ACK", attempt, first, Long.toString(generation), "100");

            peer.send("SELECT", attempt, first, "request-1", "0", "library");
            state = peer.readState(first);
            require(state.generation == generation, "retry is idempotent");
            peer.send("ACK", attempt, first, Long.toString(generation), "100");

            peer.send("SELECT", attempt, first, "stale-base", "0", "game");
            state = peer.readState(first);
            require(state.generation == generation && state.selection.equals("library"), "stale request ignored");

            peer.send("SELECT", attempt, first, "future-base", "99", "home");
            state = peer.readState(first);
            require(state.generation == generation && state.selection.equals("library"), "out-of-order request ignored");

            String recreated = newIncarnation();
            peer.send("HELLO", attempt, Long.toString(pid), launchNonce, recreated);
            state = peer.readState(recreated);
            require(state.generation == generation, "window recreation preserves selection");
            peer.ack(attempt, recreated, generation);

            peer.send("SELECT", attempt, first, "retired-window", Long.toString(generation), "game");
            state = peer.readState(recreated);
            require(state.generation == generation && state.selection.equals("library"), "old window incarnation ignored");

            peer.send("SELECT", attempt, recreated, "request-2", Long.toString(generation), "home");
            state = peer.readState(recreated);
            generation++;
            require(state.generation == generation && state.selection.equals("home"), "recreated window controls session");
            peer.ack(attempt, recreated, generation);
        }

        Thread.sleep(120);
        String reconnected = newIncarnation();
        try (TestPeer peer = TestPeer.connect(port)) {
            peer.send("HELLO", attempt, Long.toString(pid), launchNonce, reconnected);
            State state = peer.readState(reconnected);
            require(state.generation == generation && state.selection.equals("home"), "reconnect restores shared selection");
            peer.ack(attempt, reconnected, generation);

            peer.send("SELECT", attempt, first, "old-connection", Long.toString(generation), "game");
            state = peer.readState(reconnected);
            require(state.generation == generation && state.selection.equals("home"), "old connection incarnation ignored");

            peer.send("SELECT", attempt, reconnected, "request-3", Long.toString(generation), "game");
            // Close before consuming the confirmation: reconnect must recover the committed generation.
        }

        Thread.sleep(120);
        generation++;
        String recovered = newIncarnation();
        try (TestPeer peer = TestPeer.connect(port)) {
            peer.send("HELLO", attempt, Long.toString(pid), launchNonce, recovered);
            State state = peer.readState(recovered);
            require(state.generation == generation && state.selection.equals("game"), "uncertain delivery recovers committed selection");
            peer.ack(attempt, recovered, generation);
            peer.send("SELECT", attempt, reconnected, "request-3", Long.toString(generation - 1), "game");
            state = peer.readState(recovered);
            require(state.generation == generation, "retry from retired incarnation cannot replay");
        }
        System.out.println("JVM REGRESSION PASS generation=" + generation);
    }

    private void regressionClientOrdering() {
        String current = incarnation.get();
        generation.set(5);
        selection.set("home");
        handle(String.join("\t", "STATE", attempt, current, "4", "library", "old", "confirmed"));
        require(generation.get() == 5 && selection.get().equals("home"), "stale host state ignored by JVM");
        handle(String.join("\t", "STATE", attempt, newIncarnation(), "6", "library", "wrong", "confirmed"));
        require(generation.get() == 5 && selection.get().equals("home"), "foreign incarnation state ignored by JVM");
        generation.set(-1);
        selection.set("game");
        confirmed.set(false);
    }

    private void regressionRejectedIdentity() throws Exception {
        try (TestPeer peer = TestPeer.connect(port)) {
            peer.send("HELLO", attempt, Long.toString(pid + 1), launchNonce, newIncarnation());
            String response = peer.readLine();
            require(response.startsWith("REJECT\t"), "wrong process identity rejected");
        }
    }

    private static void require(boolean condition, String message) {
        if (!condition) throw new IllegalStateException("Regression failed: " + message);
    }

    private record State(long generation, String selection) {}

    private static final class TestPeer implements AutoCloseable {
        private final Socket socket;
        private final BufferedReader input;
        private final PrintWriter output;

        static TestPeer connect(int port) throws IOException {
            Socket socket = new Socket(InetAddress.getLoopbackAddress(), port);
            socket.setSoTimeout(3_000);
            socket.setTcpNoDelay(true);
            return new TestPeer(socket);
        }

        private TestPeer(Socket socket) throws IOException {
            this.socket = socket;
            input = new BufferedReader(new InputStreamReader(socket.getInputStream(), StandardCharsets.UTF_8));
            output = new PrintWriter(new OutputStreamWriter(socket.getOutputStream(), StandardCharsets.UTF_8), true);
        }

        void send(String... fields) { output.println(String.join("\t", fields)); }
        void ack(String attempt, String incarnation, long generation) {
            send("ACK", attempt, incarnation, Long.toString(generation));
        }
        String readLine() throws IOException {
            String line = input.readLine();
            if (line == null) throw new EOFException("host closed protocol connection");
            return line;
        }
        State readState(String incarnation) throws IOException {
            String[] fields = readLine().split("\\t", -1);
            require(fields.length == 7 && fields[0].equals("STATE"), "STATE response");
            require(fields[2].equals(incarnation), "STATE incarnation");
            return new State(Long.parseLong(fields[3]), fields[4]);
        }
        @Override public void close() throws IOException { socket.close(); }
    }

    private record Arguments(int port, String attempt, String nonce, boolean headlessRegression) {
        static Arguments parse(String[] args) {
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
