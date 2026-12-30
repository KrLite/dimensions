final class InputTest {
    private static void check(boolean value) {
        if (!value) throw new AssertionError();
    }

    public static void main(String[] args) {
        GameInput state = new GameInput();
        state.focused = state.captured = true;
        state.paused = false;
        for (int x : new int[] {355, 765, -1000}) {
            state.move(x, 23);
            state.button(true);
            check(state.button(false) == GameInput.Target.SURFACE && state.captured);
        }
        check(state.inputs == 3);
        state.width = state.height = 0;
        state.move(155, 0);
        state.button(true);
        check(state.button(false) == GameInput.Target.NONE && state.inputs == 3);
        state.width = 860;
        state.height = 520;
        state.move(355, 23);
        check(state.target() == GameInput.Target.SURFACE);
        state = new GameInput();
        state.focused = true;
        state.move(355, 23);
        check(state.target() == GameInput.Target.RETURN && !state.captured);
        check(state.button(true) == GameInput.Target.NONE);
        state.move(355, 220);
        state.move(355, 23);
        check(state.button(false) == GameInput.Target.NONE && !state.captured);
        state.button(true);
        state.cancel();
        check(state.button(false) == GameInput.Target.NONE && !state.captured);
        check(state.key(65, true) && !state.key(65, true));
        state.button(true);
        check(state.button(false) == GameInput.Target.RETURN && state.inputs == 1);
        state.cancel();
        state.focused = false;
        check(state.heldCount() == 0 && !state.key(65, true));
        state.focused = true;
        state.move(390, 305);
        state.button(true);
        check(state.button(false) == GameInput.Target.SURFACE);
        check(state.inputs == 2 && state.button(false) == GameInput.Target.NONE);
        check(state.key(65, true) && state.inputs == 3);
        System.out.println("GLFW gesture regression passed");
    }
}
