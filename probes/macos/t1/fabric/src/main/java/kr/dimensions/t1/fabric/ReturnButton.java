package kr.dimensions.t1.fabric;

import java.util.List;
import net.minecraft.client.gui.components.AbstractWidget;
import net.minecraft.client.gui.components.Button;
import net.minecraft.network.chat.Component;

final class ReturnButton extends Button.Plain {
    private static final int WIDTH = 120;
    private static final int MARGIN = 4;

    private ReturnButton(int x, Runnable action) {
        super(x, MARGIN, WIDTH, DEFAULT_HEIGHT, Component.translatable("dimensions_t1.return"),
                button -> { if (button.active && button.visible) action.run(); }, DEFAULT_NARRATION);
    }

    static void sync(List<AbstractWidget> buttons, int width, boolean available, Runnable action) {
        int x = Math.max(MARGIN, width - WIDTH - MARGIN);
        for (var iterator = buttons.iterator(); iterator.hasNext();) {
            if (!(iterator.next() instanceof ReturnButton button)) continue;
            if (available) {
                button.setX(x);
            } else {
                button.active = button.visible = false;
                iterator.remove();
            }
            return;
        }
        if (available) buttons.add(new ReturnButton(x, action));
    }
}
