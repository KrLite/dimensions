package kr.dimensions.t1.fabric;

import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicInteger;
import kr.dimensions.t1.WorkspacePeer.Arguments;

/** Runs with only the test driver and the remapped mod JAR, never the game classpath. */
public final class HeadlessNavigation {
    public static void main(String[] args) throws Exception {
        if (Runtime.version().feature() != 21) throw new AssertionError("Expected Java 21");
        var parent = ProcessHandle.current().parent().orElseThrow();
        var scenario = System.getenv("T1_FABRIC_REGRESSION");
        var launch = NavigationPeer.launch();
        if (scenario.equals("wrongParent")) {
            if (launch != null) throw new AssertionError("Wrong Java parent accepted");
            // Independently exercise the native gate even after the Java check rejected this PID.
            launch = new Arguments(Integer.getInteger("t1.port"), System.getProperty("t1.attempt"),
                    System.getProperty("t1.nonce"), false);
        } else if (launch == null) {
            throw new AssertionError("Launch properties rejected");
        }

        boolean connected = scenario.equals("connected");
        var tasks = new LinkedBlockingQueue<Runnable>();
        var changes = new AtomicInteger();
        var menuOpen = new AtomicBoolean(true);
        Thread main = Thread.currentThread();
        var peer = new NavigationPeer(launch, task -> {
            if (Thread.currentThread() == main) task.run();
            else tasks.add(task);
        }, changes::incrementAndGet, () -> { throw new AssertionError("Headless handoff"); });
        long deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(10);
        try {
            peer.start();
            while (parent.isAlive() || peer.available() || (connected && changes.get() < 2)) {
                if (System.nanoTime() >= deadline) throw new AssertionError("Parent/disconnect timeout");
                Runnable task = tasks.poll(50, TimeUnit.MILLISECONDS);
                if (task != null) task.run();
                if (peer.available() && menuOpen.get()) {
                    if (!connected) throw new AssertionError("Unavailable bridge enabled navigation");
                    // Leave the menu before the reply: exercise SELECT and ACK without yielding focus.
                    peer.requestReturn(menuOpen::get);
                    menuOpen.set(false);
                }
            }
            if (changes.get() != (connected ? 2 : 0)) throw new AssertionError("Unexpected visibility");
        } finally {
            peer.stop();
        }
        System.out.println("Fabric peer stopped after host exit");
    }
}
