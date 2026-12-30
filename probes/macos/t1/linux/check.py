"""Exercise the real 854x480 client at GUI scale 2 on a private 960x640 Xvfb."""
import signal
import subprocess as sp
import sys
import time
from pathlib import Path


def x(*args):
    return sp.check_output(['xdotool', *map(str, args)], text=True).strip()


def click(point):
    x('mousemove', *point, 'click', 1)


def wait(label, predicate, seconds=20):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if host is not None and host.poll() is not None:
            raise RuntimeError(f'Host exited during {label}: {host.returncode}')
        if predicate():
            print(label)
            return
        time.sleep(.2)
    raise TimeoutError(label)


def event(line, seconds=20):
    wait(line, lambda: line in events.read_text().splitlines(), seconds)


def shot(label):
    sp.run(['import', '-window', 'root', f'evidence/{label}.png'], check=True)


def button(point, width=400):
    # Vanilla buttons have a solid dark left border and a brighter stone interior.
    cx, cy = point
    pixels = sp.check_output(['import', '-window', 'root', '-crop',
                              f'12x20+{cx-width//2}+{cy-10}', '-depth', '8', 'gray:-'])
    return sum((pixels[row] < 24 or pixels[row] > 230) and pixels[row + 8] > 45
               for row in range(0, len(pixels), 12)) >= 18


def menu(label, point, width=400):
    x('mousemove', 5, 600)
    wait(label, lambda: button(point, width), 60)
    shot(label)


def focus():
    return x('getwindowfocus')


def switch(point, generation):
    click(point)
    event(f'ACK {generation} yield')
    wait('host focus', lambda: focus() != game)
    click((55, 20))
    wait('game focus', lambda: focus() == game)


events = Path('events')
with events.open('w') as output:
    mods = ':'.join(map(str, sorted(Path('/deps/mods').glob('*.jar'))))
    host = sp.Popen([sys.executable, '-u', '/test/host.py', f'-Dfabric.addMods={mods}', '-Xmx1900m', '-cp',
                     Path('/deps/cp').read_text().strip() + ':/deps/*',
                     'net.fabricmc.loader.impl.launch.knot.KnotClient', '--gameDir', '/game',
                     '--assetsDir', '/mc/assets', '--assetIndex', '29', '--version', '1.21.11',
                     '--username', 'LocalTrial', '--accessToken', '0', '--width', '854', '--height', '480'],
                    stdout=output)
try:
    event('ACK 1 normal', 60)
    title = (780, 108)
    single = (480, 316)
    # The pause grid spans 204 GUI units, unlike the 200-unit title buttons.
    pause = (479, 476)
    save = (479, 428)
    menu('title', single)
    game = focus()
    switch(title, 2)
    click(single)
    menu('create', (320, 527), 300)
    click((320, 527))
    wait('joined', lambda: 'joined the game' in Path('logs/latest.log').read_text(), 70)
    # The server join precedes the first playable client frame.
    wait('in world', lambda: 'Singleplayer' in x('getwindowfocus', 'getwindowname'), 30)
    x('key', 'Escape')
    menu('pause', pause, 240)
    click(title)  # old invisible hot zone under the tutorial must be inert
    if focus() != game or events.read_text().count('SELECT return') != 1:
        raise AssertionError('Tutorial area still triggers a return')
    switch(pause, 3)
    # Hover turns the border white. Confirm the idle button before testing removal.
    menu('before-disconnect', pause, 240)
    host.send_signal(signal.SIGUSR1)
    event('DISCONNECTED')
    wait('removed', lambda: not button(pause, 240) and button(save, 408))
    shot('disconnected')
    click(pause)
    if focus() != game or events.read_text().count('SELECT return') != 2:
        raise AssertionError('Disconnected button took focus')
    x('key', 'Escape')
    wait('resumed', lambda: not button(save, 408))
    shot('world')
    x('key', 'Escape')
    menu('paused-offline', save, 408)
    host.send_signal(signal.SIGUSR2)
    event('ACK 4 normal')
    menu('reconnected', pause, 240)
    switch(pause, 5)
    menu('before-host-exit', pause, 240)
    host.terminate()
    if host.wait(timeout=5) != -signal.SIGTERM:
        raise RuntimeError('Expected the host to terminate independently')
    host = None
    wait('orphan game still active', lambda: focus() == game and not button(pause, 240) and button(save, 408))
    shot('host-exited')
    click(save)
    wait('saved', lambda: 'All dimensions are saved' in Path('logs/latest.log').read_text())
    menu('returned', single)
    click((578, 485))
    client = Path('/proc') / Path('client.pid').read_text().strip()
    wait('client stopped', lambda: 'Stopping!' in Path('logs/latest.log').read_text() and not client.exists())
    if any(Path('mods').glob('*.jar')):
        raise AssertionError('Unexpected persistent mod installation')
except Exception:
    shot('failure')
    print(events.read_text())
    raise
