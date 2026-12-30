import java.util.BitSet;

/** Logical GLFW coordinates. A gesture belongs to the control where it started. */
final class GameInput {
    enum Target { NONE, RETURN, GAME, FULLSCREEN, SURFACE }
    private final BitSet held = new BitSet();
    private Target pressed = Target.NONE;
    boolean focused, paused = true, captured;
    int width = 860, height = 520, inputs;
    double x, y;

    void move(double x, double y) {
        this.x = x;
        this.y = y;
        if (pressed != target()) pressed = Target.NONE;
    }

    Target target() {
        if (width <= 0 || height <= 0) return Target.NONE;
        if (captured) return Target.SURFACE;
        if (x < 0 || y < 0 || x >= width || y >= height) return Target.NONE;
        if (y >= 7 && y < 45) {
            int left = width / 2 - 125;
            if (x >= left && x < left + 160) return Target.RETURN;
            if (x >= left + 162 && x < left + 250) return Target.GAME;
            if (x >= width - 149 && x < width - 12) return Target.FULLSCREEN;
        }
        return y >= 52 ? Target.SURFACE : Target.NONE;
    }

    Target button(boolean down) {
        if (down) {
            pressed = focused ? target() : Target.NONE;
            return Target.NONE;
        }
        Target hit = focused && target() == pressed ? pressed : Target.NONE;
        pressed = Target.NONE;
        if (hit == Target.SURFACE) inputs++;
        return hit;
    }

    boolean key(int code, boolean down) {
        if (code < 0) return false;
        if (!down) { held.clear(code); return false; }
        if (!focused || held.get(code)) return false;
        held.set(code);
        inputs++;
        return true;
    }

    int heldCount() { return held.cardinality(); }
    void cancel() { pressed = Target.NONE; held.clear(); }
}
