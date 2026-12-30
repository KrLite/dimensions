package kr.dimensions.t1.fabric;

import net.fabricmc.api.ClientModInitializer;
import net.fabricmc.fabric.api.client.event.lifecycle.v1.ClientLifecycleEvents;
import net.fabricmc.fabric.api.client.screen.v1.ScreenEvents;
import net.fabricmc.fabric.api.client.screen.v1.Screens;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.screens.PauseScreen;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.client.gui.screens.TitleScreen;

public final class NavigationClient implements ClientModInitializer {
    private NavigationPeer peer;

    @Override public void onInitializeClient() {
        var launch = NavigationPeer.launch();
        if (launch == null) return;

        ClientLifecycleEvents.CLIENT_STARTED.register(client -> {
            peer = new NavigationPeer(launch, client::execute,
                    () -> update(client, client.screen), client.mouseHandler::releaseMouse);
            peer.start();
        });
        ScreenEvents.AFTER_INIT.register((client, screen, width, height) -> update(client, screen));
        ClientLifecycleEvents.CLIENT_STOPPING.register(client -> {
            if (peer != null) peer.stop();
        });
    }

    private void update(Minecraft client, Screen screen) {
        if (peer == null || !(screen instanceof TitleScreen
                || screen instanceof PauseScreen pause && pause.showsPauseMenu())) return;

        boolean available = peer.available();
        if (!available && screen.getFocused() instanceof ReturnButton) screen.setFocused(null);
        ReturnButton.sync(Screens.getButtons(screen), screen.width, screen.height, available,
                screen instanceof PauseScreen,
                () -> peer.requestReturn(() -> client.screen == screen && client.isWindowActive()));
    }
}
