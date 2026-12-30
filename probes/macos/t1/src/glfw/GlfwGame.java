import java.io.*;
import java.nio.file.*;
import java.util.Arrays;
import java.util.concurrent.ConcurrentLinkedQueue;
import kr.dimensions.t1.WorkspacePeer;
import org.lwjgl.glfw.*;
import org.lwjgl.opengl.GL;
import static org.lwjgl.glfw.GLFW.*;
import static org.lwjgl.opengl.GL32C.*;

/** Self-contained Java 21 / LWJGL control. No game assets, user profiles or launcher storage. */
public final class GlfwGame extends WorkspacePeer {
    private static native boolean frontmost();
    private final GameInput input = new GameInput();
    private final ConcurrentLinkedQueue<Runnable> events = new ConcurrentLinkedQueue<>();
    private final int[] a = new int[1], b = new int[1];
    private final long[] intervals = new long[180];
    private final PrintWriter log;
    private GlfwSurface surface;
    private long window, previous;
    private int originalX, originalY, originalWidth, originalHeight, samples;
    private boolean fullscreen, recreate, toggle, standalone, enabled, noApi;
    private float elapsed;
    private final double[] cursorX = new double[1], cursorY = new double[1];

    private GlfwGame(Arguments args) throws IOException {
        super(args.port(), args.attempt(), args.nonce());
        log = new PrintWriter(Files.newBufferedWriter(Files.createTempFile("T1-GLFW-" + pid + "-", ".log")), true);
    }

    public static void main(String[] args) throws IOException {
        boolean standalone = args.length == 1 && args[0].equals("--standalone");
        try (GlfwGame game = new GlfwGame(standalone ? new Arguments(0, "standalone", "", false) : Arguments.parse(args))) {
            game.standalone = standalone;
            try { game.run(); }
            catch (RuntimeException | LinkageError error) { error.printStackTrace(game.log); throw error; }
            finally { game.log.close(); }
        }
    }

    @Override protected void dispatch(Runnable task) { events.add(task); }
    @Override protected void setStatus(String status) { log.println(status); }
    @Override protected void setControls(boolean enabled) {
        dispatch(() -> {
            this.enabled = enabled && hasBridge();
            surface.dirty = true;
            if (!enabled) release("disconnected");
        });
    }
    @Override protected void applySelection(String selection, long generation) {
        trace("state=" + selection + " generation=" + generation);
    }
    @Override protected void beforeReturn() { release("return-confirmed"); }

    private void trace(String event) {
        log.printf("%s focus=%s captured=%s paused=%s held=%d inputs=%d fullscreen=%s size=%dx%d%n",
            event, input.focused, input.captured, input.paused, input.heldCount(), input.inputs, fullscreen, input.width, input.height);
        log.flush();
    }

    private void release(String reason) {
        input.cancel();
        blur();
        if (input.captured) {
            input.captured = false;
            glfwSetInputMode(window, GLFW_CURSOR, GLFW_CURSOR_NORMAL);
        }
        surface.dirty = true;
        trace(reason);
    }

    private void capture() {
        if (input.captured || !input.focused || input.paused) return;
        glfwSetInputMode(window, GLFW_CURSOR, GLFW_CURSOR_DISABLED);
        input.captured = glfwGetInputMode(window, GLFW_CURSOR) == GLFW_CURSOR_DISABLED;
        surface.dirty = true;
    }

    private void bind() {
        glfwSetWindowFocusCallback(window, (w, focus) -> {
            input.focused = focus;
            resetSamples();
            if (focus) { capture(); trace("focused"); }
            else release("blur");
        });
        glfwSetWindowSizeCallback(window, (w, width, height) -> {
            input.width = width;
            input.height = height;
            input.cancel();
            surface.dirty = true;
            resetSamples();
        });
        if (!noApi) glfwSetFramebufferSizeCallback(window, (w, width, height) -> glViewport(0, 0, width, height));
        glfwSetCursorEnterCallback(window, (w, entered) -> { if (!entered) input.cancel(); });
        glfwSetCursorPosCallback(window, (w, x, y) -> input.move(x, y));
        glfwSetMouseButtonCallback(window, (w, button, action, mods) -> {
            if (button != GLFW_MOUSE_BUTTON_LEFT) return;
            // A click can arrive without a preceding motion event after focus changes.
            if (!input.captured) {
                glfwGetCursorPos(w, cursorX, cursorY);
                input.move(cursorX[0], cursorY[0]);
            }
            switch (input.button(action == GLFW_PRESS)) {
                case RETURN -> { if (enabled) propose("return", true); }
                case FULLSCREEN -> toggle = true;
                case SURFACE -> { if (input.paused) resetSamples(); input.paused = false; capture(); trace("click"); }
                default -> { return; }
            }
            surface.dirty = true;
        });
        glfwSetKeyCallback(window, (w, key, scan, action, mods) -> {
            if (!input.focused || action == GLFW_REPEAT) return;
            if (action == GLFW_RELEASE) { input.key(key, false); surface.dirty = true; return; }
            if ((mods & GLFW_MOD_SUPER) != 0 || key == GLFW_KEY_LEFT_SUPER || key == GLFW_KEY_RIGHT_SUPER) return;
            switch (key) {
                case GLFW_KEY_ESCAPE -> {
                    resetSamples();
                    if (fullscreen) toggle = true;
                    else { input.paused = !input.paused; if (input.paused) release("paused"); else capture(); }
                }
                case GLFW_KEY_F11 -> toggle = true;
                case GLFW_KEY_R -> recreate = true;
                case GLFW_KEY_F6 -> { if (enabled) propose("return", true); }
                default -> { if (input.key(key, true)) trace("keydown"); }
            }
            surface.dirty = true;
        });
    }

    private void changeMonitor() {
        toggle = false;
        if (fullscreen) {
            glfwSetWindowMonitor(window, 0, originalX, originalY, originalWidth, originalHeight, GLFW_DONT_CARE);
        } else {
            long monitor = glfwGetPrimaryMonitor();
            GLFWVidMode mode = glfwGetVideoMode(monitor);
            if (mode == null) return;
            glfwGetWindowPos(window, a, b);
            originalX = a[0]; originalY = b[0];
            originalWidth = input.width; originalHeight = input.height;
            glfwSetWindowMonitor(window, monitor, 0, 0, mode.width(), mode.height(), mode.refreshRate());
        }
        fullscreen = glfwGetWindowMonitor(window) != 0;
        surface.dirty = true;
        resetSamples();
        trace("monitor");
    }

    private void openWindow() {
        glfwWindowHint(GLFW_CONTEXT_VERSION_MAJOR, 3);
        glfwWindowHint(GLFW_CONTEXT_VERSION_MINOR, 2);
        glfwWindowHint(GLFW_OPENGL_PROFILE, GLFW_OPENGL_CORE_PROFILE);
        glfwWindowHint(GLFW_OPENGL_FORWARD_COMPAT, GLFW_TRUE);
        glfwWindowHint(GLFW_VISIBLE, GLFW_FALSE);
        glfwWindowHint(GLFW_FOCUSED, GLFW_FALSE);
        glfwWindowHint(GLFW_FOCUS_ON_SHOW, GLFW_FALSE);
        glfwWindowHint(GLFW_AUTO_ICONIFY, GLFW_TRUE);
        if (!noApi) {
            window = glfwCreateWindow(input.width, input.height, "T1 GLFW", 0, 0);
            if (window == 0) {
                int error = glfwGetError(null);
                if (error != GLFW_FORMAT_UNAVAILABLE && error != GLFW_VERSION_UNAVAILABLE)
                    throw new IllegalStateException("GLFW creation failed: " + error);
                noApi = true;
            }
        }
        if (noApi) {
            glfwWindowHint(GLFW_CLIENT_API, GLFW_NO_API);
            window = glfwCreateWindow(input.width, input.height, "T1 GLFW (Core Animation, no OpenGL)", 0, 0);
            if (window == 0) throw new IllegalStateException("GLFW_NO_API unavailable");
            surface = new GlfwSurface(GLFWNativeCocoa.glfwGetCocoaWindow(window));
            log.println("GLFW=" + glfwGetVersionString() + " GLFW_NO_API Core Animation");
        } else {
            glfwMakeContextCurrent(window);
            GL.createCapabilities();
            log.println("GLFW=" + glfwGetVersionString() + " GL=" + glGetString(GL_VERSION) + " renderer=" + glGetString(GL_RENDERER));
            glfwSwapInterval(1);
            glfwGetFramebufferSize(window, a, b);
            glViewport(0, 0, a[0], b[0]);
            surface = new GlfwSurface(0);
        }
        glfwSetWindowSizeLimits(window, 600, 360, GLFW_DONT_CARE, GLFW_DONT_CARE);
        bind();
        glfwShowWindow(window);
        input.focused = glfwGetWindowAttrib(window, GLFW_FOCUSED) == GLFW_TRUE;
        resetSamples();
        trace("created");
    }

    private void resetSamples() { previous = 0; samples = 0; }

    private void frame() {
        surface.draw(input, enabled, fullscreen, elapsed);
        if (!noApi) glfwSwapBuffers(window);
        long now = System.nanoTime();
        if (previous != 0 && input.focused && !input.paused) {
            intervals[samples++] = now - previous;
            elapsed += (now - previous) * 1e-9f;
            if (samples == intervals.length) {
                Arrays.sort(intervals);
                log.printf("%s n=%d p50=%d p95=%d max=%d size=%dx%d standalone=%s%n",
                    noApi ? "layer_submit_intervals_ns" : "swap_intervals_ns", samples,
                    intervals[89], intervals[170], intervals[179], input.width, input.height, standalone);
                log.flush();
                samples = 0;
            }
        }
        previous = now;
    }

    private void run() {
        GLFWErrorCallback errors = GLFWErrorCallback.create((code, detail) ->
            log.println("GLFW " + code + ": " + GLFWErrorCallback.getDescription(detail))).set();
        try {
            System.load(System.getProperty("t1.layers"));
            if (!glfwInit()) throw new IllegalStateException("GLFW unavailable");
            openWindow();
            if (!standalone) connect();
            while (!glfwWindowShouldClose(window)) {
                if (!input.focused || input.paused) glfwWaitEventsTimeout(.025);
                else if (noApi) glfwWaitEventsTimeout(1.0 / 60);
                else glfwPollEvents();
                for (Runnable task; (task = events.poll()) != null;) task.run();
                // Cocoa auto-iconifies an exclusive GLFW window on blur. Activating
                // its process alone does not restore it. Never raise a background app.
                if (fullscreen && !input.focused && glfwGetWindowAttrib(window, GLFW_ICONIFIED) == GLFW_TRUE && frontmost()) {
                    glfwRestoreWindow(window);
                }
                if (toggle) changeMonitor();
                if (recreate) {
                    recreate = false;
                    if (fullscreen) changeMonitor();
                    if (input.width <= 0 || input.height <= 0) continue;
                    release("rebuild");
                    rotateIncarnation();
                    destroyWindow();
                    openWindow();
                    if (!standalone) sendHello();
                }
                if (input.width > 0 && input.height > 0) frame();
            }
            release("exit");
        } finally {
            if (window != 0) destroyWindow();
            glfwTerminate();
            glfwSetErrorCallback(null);
            errors.free();
        }
    }

    private void destroyWindow() {
        Callbacks.glfwFreeCallbacks(window);
        if (!noApi) GL.setCapabilities(null);
        glfwDestroyWindow(window);
        window = 0;
    }
}
