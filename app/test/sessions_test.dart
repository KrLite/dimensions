import 'package:dimensions/main.dart';
import 'package:dimensions/src/resource_library.dart';
import 'package:dimensions/src/rust/api.dart';
import 'package:dimensions/strings.dart' show t;
import 'package:flutter_test/flutter_test.dart';

Instance _row(String id) => Instance(
  id: id,
  name: 'Test',
  version: '26.4.1',
  loader: 'Vanilla',
  loaderVersion: null,
  archived: false,
  pinned: false,
  memoryMb: 2048,
  lastPlayed: 0,
);

Progress _event(Stage stage, [int pid = 0]) => Progress(
  stage: stage,
  verified: 0,
  total: 0,
  pid: pid,
  speed: 0,
  remaining: 0,
);

Progress _running(int pid) => _event(Stage.running, pid);

void main() {
  const player = Profile(
    id: 'player',
    name: 'Player',
    selected: true,
    local: false,
  );
  const alternate = Profile(
    id: 'other',
    name: 'Other',
    selected: true,
    local: true,
  );
  const world = WorldTarget(
    instanceId: 'b',
    worldId: 'world1',
    folder: 'Save',
    direct: true,
    requiresCopy: false,
  );
  const games = [
    RunningGame(id: 'a', pid: 41, started: 123, demo: false),
    RunningGame(id: 'b', pid: 42, started: 345, demo: true),
  ];
  late List<String> started, discarded;
  late SessionTabs tabs;
  setUp(() {
    started = [];
    discarded = [];
    tabs = SessionTabs(
      start: (session) => started.add(session.row.id),
      discard: discarded.add,
    );
  });

  test(
    'preparation is exclusive and duplicate opens focus the existing tab',
    () {
      final game = tabs.open(_row('a'), player, false)!;
      expect(game.account, player);
      expect(game.mode, LaunchMode.online);
      expect(tabs.open(_row('b'), player, false), isNull);
      expect(tabs.nextRunning(reverse: false), isNull);
      tabs.progress(game, _running(0));
      expect(tabs.nextRunning(reverse: true), isNull);
      expect(tabs.ownsGame(game, 0), isFalse);
      tabs.progress(game, _running(1));
      expect(tabs.nextRunning(reverse: true), game);
      expect(tabs.ownsGame(game, 1), isTrue);
      final install = tabs.open(
        _row('b'),
        player,
        true,
        mode: LaunchMode.verify,
      )!;
      expect(install.title, isNot(game.title));
      expect(tabs.open(_row('a'), player, true), isNull);
      expect(tabs.focused, game);
      install.stopping = SessionStop.pause;
      tabs.finish(install, null);
      expect(install.paused, isTrue);
      expect(tabs.preparing, isFalse);
      expect(tabs.focused, game);
      final other = tabs.open(_row('c'), player, false)!;
      expect(tabs.restart(install), isFalse);
      tabs.progress(
        other,
        const Progress(
          stage: Stage.assets,
          verified: 2,
          total: 5,
          pid: 0,
          speed: 0,
          remaining: 3,
        ),
      );
      expect(other.canPause, isTrue);
      expect(other.indicator, '40%');
      expect(other.clientStatus, '${t.sessions.checkingAssets} 40%');
      other.stopping = SessionStop.pause;
      expect(other.clientStatus, t.sessions.pausing);
      tabs.finish(other, null);
      expect(tabs.restart(other), isTrue);
      expect(other.account, player);
      expect(other.mirror, isFalse);
      tabs.progress(other, _running(2));
      expect(tabs.restart(install), isTrue);
      expect(install.account, isNull);
      expect(install.mirror, isTrue);
      expect(tabs.restart(install), isFalse);
      install.stopping = SessionStop.cancel;
      tabs.finish(install, null);
      expect(tabs.focused, other);
      expect(tabs.sessions.values, [game, other]);
    },
  );

  test('running navigation wraps, skips failures and rejects reused PIDs', () {
    tabs.select(LauncherPage.library);
    GameSession start(String id, int pid) {
      final session = tabs.open(_row(id), player, false)!;
      tabs.progress(session, _running(pid));
      return session;
    }

    final game = start('a', 1);
    final other = start('c', 2);
    final third = start('d', 3);
    void neighbors(
      SessionDestination page,
      GameSession next,
      GameSession previous,
    ) {
      tabs.select(page);
      expect(tabs.nextRunning(reverse: false), next);
      expect(tabs.nextRunning(reverse: true), previous);
    }

    neighbors(LauncherPage.library, game, third);
    neighbors(game, other, third);
    neighbors(third, game, other);
    neighbors(other, third, game);
    expect(tabs.ownsGame(other, 1), isFalse);
    tabs.finish(third, null);
    tabs.finish(game, 'crash');
    expect(game.running, isFalse);
    expect(game.failure, 'crash');
    expect(tabs.focused, other);
    expect(tabs.ownsGame(game, 1), isFalse);
    expect(tabs.nextRunning(reverse: false), other);
    tabs.close(game);
    tabs.finish(other, null);
    expect(tabs.page, LauncherPage.library);
    expect(tabs.sessions, isEmpty);
    expect(tabs.ownsGame(other, 2), isFalse);
    final replacement = start('c', 2);
    expect(tabs.select(other), isFalse);
    expect(tabs.ownsGame(other, 2), isFalse);
    tabs.close(other);
    expect(tabs.focused, replacement);
    expect(tabs.ownsGame(replacement, 2), isTrue);
  });

  test('verification replaces a failed launch and neither verify nor demo uses an account', () {
    final failed = tabs.open(_row('a'), player, false)!;
    tabs.finish(failed, 'crash');
    final repair = tabs.open(
      _row('a'),
      player,
      false,
      mode: LaunchMode.verify,
    )!;
    expect(repair.verify, isTrue);
    expect(repair.account, isNull);
    expect(repair.preparing, isTrue);
    expect(tabs.focused, repair);
    tabs.finish(repair, null);
    final trial = tabs.open(_row('b'), player, false, mode: LaunchMode.demo)!;
    expect(trial.demo, isTrue);
    expect(trial.account, isNull);
  });

  test('offline launch requests an account and retry retains the original settings', () {
    tabs.select(LauncherPage.library);
    var requestedAccount = false;
    expect(
      tabs.open(
        _row('b'),
        null,
        false,
        mode: LaunchMode.offline,
        onMissingAccount: () => requestedAccount = true,
      ),
      isNull,
    );
    expect(requestedAccount, isTrue);
    expect(tabs.page, LauncherPage.library);
    expect(tabs.sessions, isEmpty);
    final offline = tabs.open(
      _row('b'),
      player,
      true,
      mode: LaunchMode.offline,
    )!;
    expect(offline.modeLabel, t.common.offline);
    tabs.finish(offline, 'failed');
    expect(
      tabs.open(_row('b'), alternate, false, mode: LaunchMode.offline),
      isNull,
    );
    expect(tabs.restart(offline), isTrue);
    expect(offline.account, player);
    expect(offline.offline, isTrue);
    expect(offline.mirror, isTrue);
    expect(offline.preparing, isTrue);
  });

  test('local accounts show offline without forcing strict offline mode', () {
    final personal = tabs.open(_row('local'), alternate, false)!;
    expect(personal.account, alternate);
    expect(personal.mode, LaunchMode.online);
    expect(personal.offline, isFalse);
    expect(personal.modeLabel, t.common.offline);
    tabs.finish(personal, null);
    final strict = tabs.open(
      _row('local'),
      alternate,
      false,
      mode: LaunchMode.offline,
    )!;
    expect(strict.offline, isTrue);
    expect(strict.modeLabel, personal.modeLabel);
  });

  test('changing or clearing a failed target retires the old attempt', () {
    final first = tabs.open(_row('b'), player, false, server: 'one.test')!;
    tabs.finish(first, 'unreachable');
    final second = tabs.open(_row('b'), player, false, server: 'two.test')!;
    expect(second.server, 'two.test');
    expect(tabs.restart(first), isFalse);
    tabs.finish(second, 'unreachable');
    final menu = tabs.open(_row('b'), player, false)!;
    expect(menu.server, isNull);
    expect(menu.preparing, isTrue);
    tabs.finish(menu, null);
    tabs.select(LauncherPage.library);
    tabs.resources.show(ResourceKind.worlds);
    final attempt = tabs.open(_row('b'), player, false, world: world)!;
    tabs.finish(attempt, 'crash');
    final plain = tabs.open(_row('b'), player, false)!;
    expect(plain.world, isNull);
    expect(tabs.restart(attempt), isFalse);
  });

  test('finishing a retried world restores its original resource query', () {
    tabs.select(LauncherPage.library);
    tabs.resources.show(ResourceKind.worlds);
    tabs.resources[ResourceKind.worlds].query = 'summit';
    final first = tabs.open(_row('b'), player, false, world: world)!;
    tabs.finish(first, 'crash');
    expect(tabs.restart(first), isTrue);
    tabs.progress(first, _running(9));
    tabs.select(LauncherPage.library);
    tabs.resources.show(ResourceKind.servers);
    tabs.resources[ResourceKind.worlds].query = 'different';
    final join = tabs.open(_row('c'), player, false, server: 'three.test')!;
    tabs.progress(join, _running(10));
    tabs.select(first);
    tabs.finish(join, null);
    expect(tabs.focused, first);
    tabs.finish(first, null);
    expect(tabs.page, LauncherPage.library);
    expect(tabs.resources.section, ResourceKind.worlds);
    expect(tabs.resources[ResourceKind.worlds].query, 'summit');
  });

  test('restoration is idempotent and does not guess ordinary launch mode', () {
    tabs.restore([_row('a'), _row('b')], games);
    final first = tabs.sessions['a']!;
    tabs.restore([_row('a')], games);
    expect(tabs.sessions, hasLength(2));
    expect(tabs.ownsGame(first, 41), isTrue);
    expect(first.verify, isFalse);
    expect(first.modeLabel, isNull);
    expect(tabs.sessions['b']!.demo, isTrue);
    expect(tabs.sessions['b']!.title, isNot(first.title));
    expect(tabs.focused, isNull);
    expect(tabs.open(_row('a'), player, false), isNull);
    expect(tabs.focused, first);
    expect(discarded, isEmpty);
  });

  test(
    'a queued developer retry waits for preparation and runs exactly once',
    () {
      tabs.restore([_row('a'), _row('b')], games);
      final first = tabs.sessions['a']!, second = tabs.sessions['b']!;
      tabs.select(first);
      final clients = [_row('one'), _row('two'), _row('three'), _row('four')];
      tabs.enqueue(clients, null, true);
      final one = tabs.sessions['one']!, two = tabs.sessions['two']!;
      final three = tabs.sessions['three']!, four = tabs.sessions['four']!;
      expect(tabs.clients, [one, two, three, four]);
      expect(one.preparing, isTrue);
      expect(one.demo, isTrue);
      expect(one.account, isNull);
      expect(two.queued, isTrue);
      expect(two.preparing, isFalse);
      expect(two.removable, isTrue);
      expect(two.canPause, isFalse);
      expect(two.clientStatus, t.sessions.queued);
      tabs.close(three);
      tabs.progress(one, _event(Stage.starting));
      expect(started, ['one']);
      expect(discarded, ['three']);
      tabs.progress(one, _running(51));
      expect(two.preparing, isTrue);
      expect(four.queued, isTrue);
      expect(tabs.focused, first);
      tabs.finish(two, 'failed');
      expect(tabs.clients.where((s) => s.failure != null), [two]);
      expect(one.clientStatus, t.sessions.running);
      expect(two.clientStatus, t.sessions.failed);
      expect(four.clientStatus, t.sessions.preparing);
      expect(tabs.select(two), isTrue);
      expect(tabs.select(one), isTrue);
      expect(tabs.ownsGame(one, 51), isTrue);
      expect(tabs.restart(two), isTrue);
      expect(tabs.restart(two), isFalse);
      expect(tabs.clients.every((s) => s.failure == null), isTrue);
      expect(tabs.page, two);
      tabs.select(LauncherPage.library);
      tabs.select(two);
      final retry = tabs.sessions['two']!;
      expect(retry.queued, isTrue);
      expect(retry.development, isTrue);
      expect(retry.row, same(clients[1]));
      expect(retry.account, isNull);
      expect(retry.mirror, isTrue);
      expect(retry.demo, isTrue);
      tabs.finish(one, null);
      expect(retry.queued, isTrue);
      expect(four.preparing, isTrue);
      tabs.progress(four, _running(54));
      expect(started, ['one', 'two', 'four', 'two']);
      tabs.progress(retry, _running(52));
      expect(tabs.page, two);
      expect(tabs.nextRunning(reverse: false), four);
      expect(tabs.nextRunning(reverse: true), second);
      tabs.select(four);
      expect(tabs.nextRunning(reverse: false), first);
      expect(tabs.nextRunning(reverse: true), two);
      tabs.select(two);
      tabs.finish(retry, 'crash');
      expect(retry.removable, isTrue);
      expect(retry.running, isFalse);
      expect(discarded, isNot(contains('two')));
      tabs.close(retry);
      tabs.close(two);
      expect(discarded, ['three', 'one', 'two']);
      expect(tabs.ownsGame(four, 54), isTrue);
      expect(tabs.ownsGame(first, 41), isTrue);
      expect(tabs.page, four);
      expect(tabs.select(two), isFalse);
      expect(tabs.ownsGame(two, 52), isFalse);
      tabs.finish(four, null);
      expect(tabs.page, LauncherPage.library);
      expect(tabs.clients, isEmpty);
    },
  );

  test(
    'pausing releases preparation and cancellation discards only its client',
    () {
      final normal = tabs.open(_row('normal'), player, false)!;
      tabs.enqueue([_row('left'), _row('right')], player, false);
      final left = tabs.sessions['left']!, right = tabs.sessions['right']!;
      for (final member in tabs.clients) {
        expect(member.queued, isTrue);
        expect(member.account, player);
        expect(member.offline, isTrue);
      }
      tabs.progress(normal, _running(60));
      expect(left.preparing, isTrue);
      expect(right.queued, isTrue);
      left.stopping = SessionStop.pause;
      tabs.finish(left, null);
      expect(right.preparing, isTrue);
      expect(left.paused, isTrue);
      expect(discarded, isEmpty);
      expect(tabs.restart(left), isTrue);
      expect(left.queued, isTrue);
      right.stopping = SessionStop.cancel;
      tabs.finish(right, 'cancelled');
      expect(left.preparing, isTrue);
      expect(discarded, ['right']);
      expect(normal.running, isTrue);
      expect(tabs.page, normal);
      expect(left.account, player);
      expect(left.offline, isTrue);
      tabs.finish(left, 'failed');
      expect(tabs.restart(left), isTrue);
      expect(left.account, player);
      expect(left.offline, isTrue);
    },
  );

  test(
    'stale disconnection cannot discard a recovered replacement process',
    () {
      tabs.restore([_row('b'), _row('unknown')], games, development: true);
      final client = tabs.sessions.values.single;
      expect(client.development, isTrue);
      expect(tabs.ownsGame(client, 42), isTrue);
      expect(client.demo, isTrue);
      const replacement = RunningGame(
        id: 'b',
        pid: 43,
        started: 678,
        demo: true,
      );
      tabs.select(client);
      tabs.disconnected(client, [replacement]);
      final current = tabs.sessions['b']!;
      expect(tabs.ownsGame(current, 43), isTrue);
      expect(tabs.focused, current);
      tabs.disconnected(client, [games.last]);
      expect(tabs.ownsGame(current, 43), isTrue);
      expect(tabs.select(client), isFalse);
      expect(discarded, isEmpty);
      tabs.disconnected(current, []);
      expect(tabs.sessions, isEmpty);
      expect(discarded, ['b']);
      tabs.restore([_row('a')], games, development: true);
      final local = tabs.clients.single;
      expect(local.offline, isTrue);
      expect(local.account, isNull);
    },
  );

  test('offline names exclude local duplicates and invalid player names', () {
    const accounts = [player, alternate];
    for (final name in ['pLaYeR', 'A_0', '0123456789abcdef']) {
      expect(offlineNameError(name, accounts), isNull, reason: name);
    }
    for (final name in [
      'oThEr',
      '',
      'ab',
      '0123456789abcdefg',
      'A B',
      'abc ',
      'a-b',
      '玩家1',
    ]) {
      expect(offlineNameError(name, accounts), isNotNull, reason: name);
    }
  });

  test('client columns adapt to available width', () {
    expect(clientColumns(4, 720), 4);
    expect(clientColumns(3, 540), 3);
    expect(clientColumns(4, 400), 2);
    expect(clientColumns(2, 280), 2);
    expect(clientColumns(4, 220), 1);
  });
}
