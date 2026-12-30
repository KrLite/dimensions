package kr.dimensions.t1.fabric;

import java.util.List;
import net.minecraft.client.gui.components.AbstractWidget;
import net.minecraft.client.gui.components.Button;
import net.minecraft.network.chat.Component;

final class ReturnButton extends Button.Plain {
    private static final int WIDTH = 120;
    private static final int MARGIN = 4;

    private ReturnButton(int x, int y, Runnable action) {
        super(x, y, WIDTH, DEFAULT_HEIGHT, Component.translatable("dimensions_t1.return"),
                button -> { if (button.active && button.visible) action.run(); }, DEFAULT_NARRATION);
    }

    static void sync(List<AbstractWidget> buttons, int width, int height, boolean available,
                     boolean belowMenu, Runnable action) {
        ReturnButton current = null;
        for (var iterator = buttons.iterator(); iterator.hasNext();) {
            if (!(iterator.next() instanceof ReturnButton button)) continue;
            current = button;
            iterator.remove();
            break;
        }

        int x = belowMenu ? (width - WIDTH) / 2 : Math.max(MARGIN, width - WIDTH - MARGIN);
        int y = belowMenu ? pauseY(buttons, x, height) : MARGIN;
        if (!available || x < MARGIN || y < 0) {
            if (current != null) current.active = current.visible = false;
            return;
        }
        if (current == null) current = new ReturnButton(x, y, action);
        else {
            current.setX(x);
            current.setY(y);
        }
        buttons.add(current);
    }

    private static int pauseY(List<AbstractWidget> buttons, int x, int height) {
        int center = x + WIDTH / 2;
        int y = MARGIN;
        for (AbstractWidget button : buttons) {
            if (button.getX() <= center && center < button.getRight())
                y = Math.max(y, button.getBottom() + MARGIN);
        }

        boolean moved;
        do {
            moved = false;
            for (AbstractWidget button : buttons) {
                if (x < button.getRight() && x + WIDTH > button.getX()
                        && y < button.getBottom() && y + DEFAULT_HEIGHT > button.getY()) {
                    y = button.getBottom() + MARGIN;
                    moved = true;
                }
            }
        } while (moved && y + DEFAULT_HEIGHT + MARGIN <= height);
        return y + DEFAULT_HEIGHT + MARGIN <= height ? y : -1;
    }
}
