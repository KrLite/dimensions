package kr.dimensions.t1.fabric;

import java.util.UUID;
import java.util.concurrent.Executor;
import java.util.function.BooleanSupplier;
import kr.dimensions.t1.WorkspacePeer;

final class NavigationPeer extends WorkspacePeer {
    private final Executor client;
    private final Runnable refresh;
    private final Runnable releaseMouse;
    private BooleanSupplier origin;
    private boolean running;
    private boolean visible;

    static Arguments launch() {
        int port = Integer.getInteger("t1.port", 0);
        int host = Integer.getInteger("t1.hostPID", -1);
        String attempt = System.getProperty("t1.attempt", "");
        String nonce = System.getProperty("t1.nonce", "");
        if (port < 1 || port > 65535 || host <= 1 || System.getProperty("t1.activation", "").isBlank()
                || ProcessHandle.current().parent().map(ProcessHandle::pid).orElse(-1L) != host) return null;
        try {
            if (!UUID.fromString(attempt).toString().equalsIgnoreCase(attempt)
                    || !UUID.fromString(nonce).toString().equalsIgnoreCase(nonce)) return null;
        } catch (IllegalArgumentException malformed) {
            return null;
        }
        return new Arguments(port, attempt, nonce, false);
    }

    NavigationPeer(Arguments args, Executor client, Runnable refresh, Runnable releaseMouse) {
        super(args.port(), args.attempt(), args.nonce());
        this.client = client;
        this.refresh = refresh;
        this.releaseMouse = releaseMouse;
    }

    void start() {
        running = true;
        connect();
    }

    void stop() {
        running = false;
        close();
        syncControls();
    }

    boolean available() {
        return running && hasBridge() && confirmed.get();
    }

    void requestReturn(BooleanSupplier currentMenu) {
        if (!available() || !currentMenu.getAsBoolean()) return;
        origin = currentMenu;
        propose("return", true);
    }

    @Override protected void dispatch(Runnable task) {
        client.execute(() -> {
            if (!running) return;
            // A delayed confirmation must not activate the host after resuming play.
            if (origin != null && !origin.getAsBoolean()) {
                blur();
                origin = null;
            }
            task.run();
        });
    }

    @Override protected void setControls(boolean enabled) {
        client.execute(this::syncControls);
    }

    private void syncControls() {
        boolean available = available();
        if (!available) origin = null;
        if (visible != available) {
            visible = available;
            refresh.run();
        }
    }

    @Override protected void applySelection(String selected, long generation) {
        origin = null;
    }

    @Override protected void beforeReturn() {
        releaseMouse.run();
    }

    @Override protected void setStatus(String text) {
        System.getLogger("dimensions_t1_navigation").log(System.Logger.Level.DEBUG, text);
    }
}
