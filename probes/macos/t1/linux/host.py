#!/usr/bin/env python3
import os
import signal
import socket
import subprocess
import sys
import threading
import uuid
import tkinter as tk

root = tk.Tk()
root.title("Dimensions T1 Host")
root.geometry("150x50+0+0")
root.resizable(False, False)
root.update()
os.environ["T1_HOST_WINDOW"] = root.wm_frame()

ATTEMPT = str(uuid.uuid4())
NONCE = str(uuid.uuid4())
HOST_PID = os.getpid()
paused = threading.Event()
stopping = threading.Event()
lock = threading.Lock()
active = None
generation = 0
selection = "home"
incarnation = None


def event(*fields):
    print(" ".join(map(str, fields)), flush=True)


def send(writer, *fields):
    writer.write("\t".join(map(str, fields)) + "\n")
    writer.flush()


def state(writer, request):
    send(writer, "STATE", ATTEMPT, incarnation, generation, selection, request, "confirmed")


def disconnect():
    global active
    with lock:
        connection = active
        active = None
    if connection is not None:
        try:
            connection.shutdown(socket.SHUT_RDWR)
        except OSError:
            pass
        connection.close()


def suspend(_signum, _frame):
    paused.set()
    disconnect()


def resume(_signum, _frame):
    paused.clear()


signal.signal(signal.SIGUSR1, suspend)
signal.signal(signal.SIGUSR2, resume)

listener = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
listener.bind(("127.0.0.1", 0))
listener.listen()
listener.settimeout(0.1)
port = listener.getsockname()[1]

java = [
    "/opt/java/openjdk/bin/java",
    f"-Dt1.port={port}",
    f"-Dt1.hostPID={HOST_PID}",
    f"-Dt1.attempt={ATTEMPT}",
    f"-Dt1.nonce={NONCE}",
    "-Dt1.activation=/game/x.so",
    *sys.argv[1:],
]
client_log = open("/game/client.log", "wb")
child = subprocess.Popen(java, cwd="/game", stdout=client_log, stderr=subprocess.STDOUT)
with open('client.pid', 'w') as pid_file:
    print(child.pid, file=pid_file)


def serve(connection):
    global generation, selection, incarnation, active
    try:
        reader = connection.makefile("r", encoding="utf-8", newline="\n")
        writer = connection.makefile("w", encoding="utf-8", newline="\n")
        for raw in reader:
            fields = raw.rstrip("\r\n").split("\t")
            if len(fields) == 5 and fields[0] == "HELLO":
                if fields[1] != ATTEMPT or fields[2] != str(child.pid) or fields[3] != NONCE:
                    send(writer, "REJECT", "process identity mismatch")
                    break
                incarnation = fields[4]
                generation += 1
                selection = "game"
                event("HELLO")
                state(writer, "-")
            elif len(fields) == 6 and fields[0] == "SELECT":
                if fields[1] != ATTEMPT or fields[2] != incarnation:
                    continue
                try:
                    base = int(fields[4])
                except ValueError:
                    continue
                if base != generation or fields[5] != "return":
                    state(writer, "-")
                    continue
                event("SELECT", "return")
                generation += 1
                selection = "home"
                state(writer, fields[3])
            elif len(fields) in (4, 5) and fields[0] == "ACK":
                if fields[1] != ATTEMPT or fields[2] != incarnation:
                    continue
                try:
                    incoming = int(fields[3])
                except ValueError:
                    continue
                if incoming != generation:
                    continue
                event("ACK", generation, "yield" if len(fields) == 5 else "normal")
    except (OSError, ValueError):
        pass
    finally:
        try:
            connection.close()
        except OSError:
            pass
        with lock:
            if active is connection:
                active = None
        event("DISCONNECTED")


def accept_loop():
    global active
    while not stopping.is_set():
        if paused.is_set():
            stopping.wait(0.05)
            continue
        try:
            connection, _ = listener.accept()
        except socket.timeout:
            continue
        except OSError:
            return
        if paused.is_set():
            connection.close()
            continue
        with lock:
            old = active
            active = connection
        if old is not None:
            old.close()
        serve(connection)


threading.Thread(target=accept_loop, name="t1-linux-host", daemon=True).start()

def activate_game():
    subprocess.run(
        ["xdotool", "search", "--onlyvisible", "--name", "^Minecraft", "windowraise", "windowfocus"],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        check=False,
    )


tk.Button(root, text="Game", command=activate_game).pack(fill="both", expand=True)


def reap():
    code = child.poll()
    if code is None:
        root.after(50, reap)
    else:
        root.quit()


root.after(50, reap)
root.mainloop()
stopping.set()
disconnect()
listener.close()
code = child.wait()
client_log.close()
sys.exit(code)
