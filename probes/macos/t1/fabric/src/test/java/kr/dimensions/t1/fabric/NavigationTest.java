package kr.dimensions.t1.fabric;

import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.io.PrintWriter;
import java.net.InetAddress;
import java.net.ServerSocket;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.UUID;
import java.util.concurrent.Callable;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicInteger;
import net.minecraft.client.gui.components.AbstractWidget;
import net.minecraft.client.gui.components.Button;
import net.minecraft.client.input.KeyEvent;
import net.minecraft.network.chat.Component;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.*;

final class NavigationTest {
    @Test void reinitResizeAndDisconnectPreserveOtherButtons() {
        var buttons = new ArrayList<AbstractWidget>();
        var presses = new AtomicInteger();
        Button other = Button.builder(Component.translatable("dimensions_t1.return"), b -> fail()).build();
        buttons.add(other);
        ReturnButton.sync(buttons, 400, 240, false, false, presses::incrementAndGet);
        assertEquals(List.of(other), buttons);
        ReturnButton.sync(buttons, 400, 240, true, false, presses::incrementAndGet);
        ReturnButton button = assertInstanceOf(ReturnButton.class, buttons.getLast());
        int x = button.getX();
        ReturnButton.sync(buttons, 480, 240, true, false, presses::incrementAndGet);
        assertEquals(List.of(other, button), buttons);
        assertEquals(x + 80, button.getX());
        var enter = new KeyEvent(257, 0, 0);
        button.onPress(enter);
        assertEquals(1, presses.get());
        ReturnButton.sync(buttons, 480, 240, false, false, presses::incrementAndGet);
        assertEquals(List.of(other), buttons);
        button.onPress(enter);
        assertEquals(1, presses.get());
        ReturnButton.sync(buttons, 480, 240, true, false, presses::incrementAndGet);
        assertNotSame(button, buttons.getLast());
        buttons.clear();
        ReturnButton.sync(buttons, 480, 240, true, false, presses::incrementAndGet);
        assertEquals(1, buttons.size());
    }

    @Test void pauseButtonFollowsMenuAndAvoidsModControls() {
        var buttons = new ArrayList<AbstractWidget>();
        Button menuLast = Button.builder(Component.literal("Disconnect"), b -> fail())
                .bounds(111, 168, 204, 20).build();
        Button modControl = Button.builder(Component.literal("A very long translated control label"), b -> fail())
                .bounds(153, 192, 30, 20).build();
        buttons.add(menuLast);
        buttons.add(modControl);

        ReturnButton.sync(buttons, 427, 240, true, true, () -> {});
        ReturnButton button = assertInstanceOf(ReturnButton.class, buttons.getLast());
        assertAll(
                () -> assertEquals(153, button.getX()),
                () -> assertEquals(216, button.getY()),
                () -> assertEquals(120, button.getWidth()));

        ReturnButton.sync(buttons, 427, 240, true, true, () -> {});
        assertSame(button, buttons.getLast());
        assertEquals(3, buttons.size());

        Button blocker = Button.builder(Component.literal("Mod footer"), b -> fail())
                .bounds(153, 216, 30, 20).build();
        buttons.add(blocker);
        ReturnButton.sync(buttons, 427, 240, true, true, () -> {});
        assertEquals(List.of(menuLast, modControl, blocker), buttons);
        button.onPress(new KeyEvent(257, 0, 0));

        buttons.remove(modControl);
        buttons.remove(blocker);
        menuLast.setX((854 - menuLast.getWidth()) / 2);
        ReturnButton.sync(buttons, 854, 480, true, true, () -> {});
        ReturnButton scaled = assertInstanceOf(ReturnButton.class, buttons.getLast());
        assertEquals((854 - 120) / 2, scaled.getX());
        assertEquals(192, scaled.getY());
    }

    @Test void absentOrInvalidHostDoesNotStartNavigation() {
        assertNull(NavigationPeer.launch());
        new NavigationClient().onInitializeClient();
        try {
            configure(65536);
            assertNull(NavigationPeer.launch());
            System.setProperty("t1.port", "12345");
            System.setProperty("t1.hostPID", Long.toString(ProcessHandle.current().pid()));
            assertNull(NavigationPeer.launch());
            configure(12345);
            System.setProperty("t1.attempt", "invalid\tfield");
            assertNull(NavigationPeer.launch());
        } finally {
            clearLaunch();
        }
    }

    private static void configure(int port) {
        System.setProperty("t1.port", Integer.toString(port));
        System.setProperty("t1.hostPID", Long.toString(ProcessHandle.current().parent().orElseThrow().pid()));
        System.setProperty("t1.attempt", UUID.randomUUID().toString());
        System.setProperty("t1.nonce", UUID.randomUUID().toString());
    }

    private static void clearLaunch() {
        for (String key : List.of("t1.port", "t1.hostPID", "t1.attempt", "t1.nonce")) System.clearProperty(key);
    }

    @Test void handshakeDisconnectAndReconnection() throws Exception {
        String library = System.getProperty("t1.activation");
        try {
            exercise("/missing/libT1Activation.dylib", false);
            if (library != null) exercise(library, true);
        } finally {
            if (library == null) System.clearProperty("t1.activation");
            else System.setProperty("t1.activation", library);
            clearLaunch();
        }
    }

    private static void exercise(String library, boolean bridge) throws Exception {
        try (var server = new ServerSocket(0, 1, InetAddress.getLoopbackAddress())) {
            server.setSoTimeout(5000);
            configure(server.getLocalPort());
            System.setProperty("t1.activation", library);
            connectTwice(server, bridge);
        }
    }

    private static void connectTwice(ServerSocket server, boolean bridge) throws Exception {
        var launch = NavigationPeer.launch();
        assertNotNull(launch);
        var tasks = new LinkedBlockingQueue<Runnable>();
        var updates = new AtomicInteger();
        var peer = new NavigationPeer(launch, tasks::add, updates::incrementAndGet,
                () -> fail("A stale confirmation must never release the mouse"));
        try {
            peer.start();
            String previous = null;
            for (int round = 0; round < 2; round++) {
                try (var socket = server.accept()) {
                    socket.setSoTimeout(5000);
                    var input = new BufferedReader(new InputStreamReader(socket.getInputStream(), StandardCharsets.UTF_8));
                    var output = new PrintWriter(socket.getOutputStream(), true, StandardCharsets.UTF_8);
                    String[] hello = input.readLine().split("\t");
                    assertEquals("HELLO", hello[0]);
                    assertEquals(launch.attempt(), hello[1]);
                    assertEquals(launch.nonce(), hello[3]);
                    String window = hello[4];
                    assertNotEquals(previous, window);
                    assertFalse(peer.available());
                    String state = "STATE\t" + launch.attempt() + "\t";
                    if (previous != null) output.println(state + previous + "\t1\tgame\t-\t-");
                    output.println(state + window + "\t0\tgame\t-\t-");
                    drainUntil(tasks, input::ready);
                    assertEquals("ACK\t" + launch.attempt() + "\t" + window + "\t0", input.readLine());
                    assertEquals(bridge, peer.available());
                    if (bridge) {
                        drainUntil(tasks, () -> updates.get() == 1);
                        peer.requestReturn(() -> false);
                        peer.requestReturn(() -> true);
                        String[] request = input.readLine().split("\t");
                        assertEquals("SELECT", request[0]);
                        assertEquals("return", request[5]);
                        assertEquals(window, request[2]);
                        output.println(state + window + "\t1\tgame\t" + request[3] + "\t-");
                        drainUntil(tasks, input::ready);
                        assertEquals("ACK\t" + launch.attempt() + "\t" + window + "\t1", input.readLine());
                    }
                    previous = window;
                }
                if (bridge) {
                    drainUntil(tasks, () -> updates.get() == 2);
                    assertFalse(peer.available());
                    updates.set(0);
                }
            }
        } finally {
            peer.stop();
        }
        tasks.forEach(Runnable::run);
        assertFalse(peer.available());
    }

    private static void drainUntil(LinkedBlockingQueue<Runnable> tasks, Callable<Boolean> done) throws Exception {
        long deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(5);
        while (!done.call()) {
            if (System.nanoTime() >= deadline) fail("Timed out waiting for workspace response");
            Runnable next = tasks.poll(20, TimeUnit.MILLISECONDS);
            if (next != null) next.run();
        }
    }
}
