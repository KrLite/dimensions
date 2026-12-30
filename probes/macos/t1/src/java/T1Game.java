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
import kr.dimensions.t1.WorkspacePeer;
import java.util.concurrent.atomic.AtomicLong;

/** A separate JVM-side stand-in for a game using only supported in-process UI hooks. */
public final class T1Game extends WorkspacePeer {

    private JFrame frame;
    private final AtomicLong clicks = new AtomicLong();
    private final JLabel status = new JLabel("Connecting to native workspace…");
    private final JLabel generationLabel = new JLabel("Selection generation: unconfirmed");
    private final JPanel gameSurface = new JPanel(new BorderLayout());
    private final JToggleButton home = tab("Home", "home");
    private final JToggleButton library = tab("Library", "library");
    private final JToggleButton game = tab("Game", "game");

    private T1Game(int port, String attempt, String launchNonce) {
        super(port, attempt, launchNonce);
    }

    public static void main(String[] args) throws Exception {
        Arguments arguments = Arguments.parse(args);
        T1Game probe = new T1Game(arguments.port(), arguments.attempt(), arguments.nonce());
        if (arguments.headlessRegression()) {
            probe.runRegression();
        } else {
            probe.runGui();
        }
    }

    private void runGui() throws Exception {
        SwingUtilities.invokeAndWait(this::createWindow);
        connect();
    }

    @Override protected void dispatch(Runnable task) { SwingUtilities.invokeLater(task); }
    @Override protected void beforeReturn() { /* Swing never captures the pointer. */ }

    private void createWindow() {
        frame = new JFrame("T1 JVM Game — " + shortAttempt());
        frame.setDefaultCloseOperation(WindowConstants.DISPOSE_ON_CLOSE);
        frame.addWindowListener(new WindowAdapter() {
            @Override public void windowClosed(WindowEvent event) {
                if (event.getWindow() != frame) return;
                close();
            }
        });

        frame.addWindowFocusListener(new WindowAdapter() {
            @Override public void windowLostFocus(WindowEvent event) {
                blur();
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
        button.addActionListener(event -> propose(value, frame.isFocused() && EventQueue.getCurrentEvent() instanceof InputEvent));
        return button;
    }


    @Override protected void applySelection(String selected, long selectedGeneration) {
        SwingUtilities.invokeLater(() -> {
            home.setSelected(selected.equals("home"));
            library.setSelected(selected.equals("library"));
            game.setSelected(selected.equals("game"));
            generationLabel.setText("Selection generation: " + (selectedGeneration < 0 ? "unconfirmed" : selectedGeneration));
        });
    }

    @Override protected void setControls(boolean enabled) {
        SwingUtilities.invokeLater(() -> {
            home.setEnabled(enabled);
            library.setEnabled(enabled);
            game.setEnabled(enabled);
        });
    }

    @Override protected void setStatus(String text) {
        SwingUtilities.invokeLater(() -> status.setText(text));
    }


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
            require(state.generation == generation && state.selection.equals("library"), "retry is idempotent");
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

}
