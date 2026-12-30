import 'dart:async';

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

final class _Runtime implements SessionRuntime {
  final launches = <StreamController<Progress>>[];
  final stops = <Completer<bool>>[];
  final recoveryChecks = <Completer<List<SessionRecoveryResult>>>[];
  final recoveryTargets = <List<SessionRecoveryTarget>>[];

  @override
  Stream<Progress> launchEvents(GameSession session) {
    final controller = StreamController<Progress>();
    launches.add(controller);
    return controller.stream;
  }

  @override
  Future<bool> stop(GameSession session) {
    final result = Completer<bool>();
    stops.add(result);
    return result.future;
  }

  @override
  Future<List<SessionRecoveryResult>> recover(
    List<SessionRecoveryTarget> targets,
  ) {
    recoveryTargets.add(targets);
    final result = Completer<List<SessionRecoveryResult>>();
    recoveryChecks.add(result);
    return result.future;
  }
}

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
    SessionProcess(
      id: 'a',
      attempt: 'attempt-a',
      pid: 41,
      started: 123,
      demo: false,
    ),
    SessionProcess(
      id: 'b',
      attempt: 'attempt-b',
      pid: 42,
      started: 345,
      demo: true,
    ),
  ];
  late List<String> started;
  late SessionTabs tabs;
  setUp(() {
    started = [];
    tabs = SessionTabs(start: (session) => started.add(session.row.id));
  });

  test(
    'preparation is exclusive and duplicate opens focus the existing tab',
    () {
      final game = tabs.open(_row('a'), player, false)!;
      expect(game.account, player);
      expect(game.mode, LaunchMode.online);
      expect(tabs.open(_row('a'), player, false), isNull);
      expect(tabs.focused, game);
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
      expect(tabs.restart(install), isTrue);
      expect(install.queued, isTrue);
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
      expect(other.stageText, t.sessions.checkingAssets);
      other.stopping = SessionStop.pause;
      expect(other.stageText, t.sessions.pausing);
      tabs.finish(other, null);
      expect(install.preparing, isTrue);
      expect(tabs.restart(other), isTrue);
      expect(other.account, player);
      expect(other.mirror, isFalse);
      expect(other.queued, isTrue);
      tabs.progress(install, _running(2));
      expect(other.preparing, isTrue);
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
    expect(offline.modeLabel, t.library.playOffline);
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
    expect(personal.modeLabel, t.accounts.offlineAccount);
    tabs.finish(personal, null);
    final strict = tabs.open(
      _row('local'),
      alternate,
      false,
      mode: LaunchMode.offline,
    )!;
    expect(strict.offline, isTrue);
    expect(strict.modeLabel, t.library.playOffline);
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
  });

  test(
    'ordinary sessions prepare serially and queued retries keep settings',
    () {
      final first = tabs.open(_row('one'), player, true)!;
      final second = tabs.open(_row('two'), alternate, false)!;
      final third = tabs.open(_row('three'), player, false)!;
      expect(first.preparing, isTrue);
      expect(second.queued, isTrue);
      expect(third.queued, isTrue);
      expect(started, ['one']);

      tabs.progress(first, _running(51));
      expect(second.preparing, isTrue);
      expect(started, ['one', 'two']);
      tabs.finish(second, 'failed');
      expect(third.preparing, isTrue);
      expect(started, ['one', 'two', 'three']);
      expect(tabs.restart(second), isTrue);
      expect(second.queued, isTrue);
      expect(second.account, alternate);
      expect(second.mirror, isFalse);

      tabs.progress(third, _running(53));
      expect(second.preparing, isTrue);
      expect(started, ['one', 'two', 'three', 'two']);
    },
  );

  test('pausing and cancellation release preparation to queued sessions', () {
    final left = tabs.open(_row('left'), player, false)!;
    final right = tabs.open(_row('right'), player, false)!;
    tabs.progress(left, _event(Stage.assets));
    left.stopping = SessionStop.pause;
    tabs.finish(left, null);
    expect(left.paused, isTrue);
    expect(right.preparing, isTrue);
    expect(tabs.restart(left), isTrue);
    expect(left.queued, isTrue);
    right.stopping = SessionStop.cancel;
    tabs.finish(right, 'cancelled');
    expect(tabs.sessions.containsKey('right'), isFalse);
    expect(left.preparing, isTrue);
  });

  test('stale disconnection cannot remove a recovered replacement process', () {
    tabs.restore([_row('b'), _row('unknown')], games);
    final client = tabs.sessions.values.single;
    expect(tabs.ownsGame(client, 42), isTrue);
    expect(client.demo, isTrue);
    const replacement = SessionProcess(
      id: 'b',
      attempt: 'replacement-b',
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
    tabs.disconnected(current, []);
    expect(tabs.sessions, isEmpty);
    tabs.restore([_row('a')], games);
    final local = tabs.sessions.values.single;
    expect(local.mode, isNull);
    expect(local.account, isNull);
  });

  group('session owner', () {
    late _Runtime runtime;
    late SessionOwner owner;
    late List<GameSession> settled;
    late int changes;

    setUp(() {
      runtime = _Runtime();
      settled = [];
      changes = 0;
      owner = SessionOwner(
        runtime: runtime,
        changed: () => changes++,
        settled: (session, _) => settled.add(session),
        failureMessage: (failure) => failure.toString(),
      );
    });

    test(
      'repair requires consent for the same offline world and stops on error',
      () async {
        final session = owner.open(
          _row('b'),
          player,
          true,
          mode: LaunchMode.offline,
          world: world,
        )!;
        runtime.launches.single.add(_event(Stage.missingFiles));
        await runtime.launches.single.close();
        await pumpEventQueue();
        expect(session.needsFiles, isTrue);
        expect(session.failure, t.sessions.repairOffline);
        expect(owner.restart(session), isFalse);
        expect(runtime.launches, hasLength(1));
        expect(owner.restart(session, repair: true), isTrue);
        expect(owner.restart(session, repair: true), isFalse);
        expect(session.world, same(world));
        expect(session.account, same(player));
        expect(session.offline, isTrue);
        expect(session.mirror, isTrue);
        runtime.launches.last.addError('Network unavailable');
        await pumpEventQueue();
        expect(session.failure, 'Network unavailable');
        expect(session.needsFiles, isFalse);
        expect(session.running, isFalse);
        expect(owner.restart(session, repair: true), isFalse);
        expect(owner.restart(session), isTrue);
        runtime.launches.last.addError('Launch online with this account first');
        await pumpEventQueue();
        expect(session.needsFiles, isFalse);
        expect(session.failure, 'Launch online with this account first');
        expect(runtime.launches, hasLength(3));
      },
    );

    test('cancel during repair does not launch or retain consent', () async {
      final session = owner.open(
        _row('b'),
        alternate,
        false,
        mode: LaunchMode.offline,
      )!;
      runtime.launches.single.add(_event(Stage.missingFiles));
      await runtime.launches.single.close();
      await pumpEventQueue();
      expect(owner.restart(session, repair: true), isTrue);
      runtime.launches.last.add(_event(Stage.assets));
      await pumpEventQueue();
      final cancel = owner.requestStop(session, SessionStop.cancel);
      runtime.stops.single.complete(true);
      expect(await cancel, isTrue);
      await runtime.launches.last.close();
      await pumpEventQueue();
      expect(owner.sessions, isEmpty);
      expect(owner.restart(session, repair: true), isFalse);
      final next = owner.open(
        session.row,
        alternate,
        false,
        mode: LaunchMode.offline,
      )!;
      runtime.launches.last.add(_event(Stage.missingFiles));
      await runtime.launches.last.close();
      await pumpEventQueue();
      expect(next.needsFiles, isTrue);
      expect(runtime.launches, hasLength(3));
    });

    test(
      'serial preparation remains independent for 1, 2, and 4 sessions',
      () async {
        for (final count in [1, 2, 4]) {
          final rows = [for (var i = 0; i < count; i++) _row('$count-$i')];
          for (final row in rows) {
            owner.open(row, player, false);
          }
          expect(runtime.launches, hasLength(1));
          for (var i = 0; i < count; i++) {
            final session = owner.sessions[rows[i].id]!;
            expect(session.account, player);
            expect(session.mode, LaunchMode.online);
            runtime.launches[i].add(_running(100 + i));
            await pumpEventQueue();
            if (i + 1 < count) expect(runtime.launches, hasLength(i + 2));
          }
          for (final controller in runtime.launches) {
            await controller.close();
          }
          await pumpEventQueue();
          expect(owner.sessions, isEmpty);
          runtime.launches.clear();
        }
      },
    );

    test('once the child is running stale preparation and another attempt cannot replace its log', () async {
      final row = _row('owned');
      final session = owner.open(row, player, false)!;
      final first = runtime.launches.single;
      const running = Progress(
        stage: Stage.running,
        attempt: 'same',
        pid: 24,
        verified: 0,
        total: 0,
        remaining: 0,
        speed: 0,
      );
      first.add(running);
      first.add(_event(Stage.libraries));
      first.add(
        const Progress(
          stage: Stage.running,
          attempt: 'other',
          pid: 25,
          verified: 0,
          total: 0,
          remaining: 0,
          speed: 0,
        ),
      );
      await pumpEventQueue();
      expect(session.gamePid, 24);
      expect(session.progress, same(running));
      expect(session.recoveryAttempt, 'same');
      await first.close();
    });

    test('window actions require a fresh match and rejected identity disables shortcuts', () async {
      owner.restore([_row('a')], [games.first]);
      final row = owner.sessions['a']!;
      final check = owner.verifyWindow(row, 41);
      final command = runtime.recoveryTargets.single.single;
      runtime.recoveryChecks.single.complete([
        SessionRecoveryResult.temporarilyUnconfirmed(command),
      ]);
      expect(await check, isNull);
      expect(owner.nextRunning(reverse: false), isNull);
      expect(owner.canRestart(row), isFalse);
      expect(owner.canRequestStop(row, SessionStop.cancel), isFalse);
      expect(await owner.verifyWindow(row, 41), isNull);
      final retry = owner.checkRecovery();
      runtime.recoveryChecks.last.complete([
        SessionRecoveryResult.running(
          runtime.recoveryTargets.last.single,
          games.first,
        ),
      ]);
      await retry;
      expect(row.gamePid, 41);
      expect(row.stageText, t.sessions.recovered);
      final accepted = owner.verifyWindow(row, 41);
      runtime.recoveryChecks.last.complete([
        SessionRecoveryResult.running(
          runtime.recoveryTargets.last.single,
          games.first,
        ),
      ]);
      expect(await accepted, same(games.first));
    });

    test(
      'a disconnected stream preserves a still-owned ordinary attempt',
      () async {
        final row = owner.open(_row('a'), player, false)!;
        runtime.launches.single.add(
          const Progress(
            stage: Stage.running,
            pid: 41,
            attempt: 'attempt-a',
            total: 0,
            verified: 0,
            remaining: 0,
            speed: 0,
          ),
        );
        runtime.launches.single.addError('disconnected');
        await pumpEventQueue();
        expect(row.temporarilyUnconfirmed, isTrue);
        final retry = owner.checkRecovery();
        runtime.recoveryChecks.last.complete([
          SessionRecoveryResult.running(
            runtime.recoveryTargets.last.single,
            games.first,
          ),
        ]);
        await retry;
        expect(row.gamePid, 41);
        final end = owner.checkRecovery();
        runtime.recoveryChecks.last.complete([
          SessionRecoveryResult.ended(runtime.recoveryTargets.last.single),
        ]);
        await end;
        expect(owner.sessions, isEmpty);
      },
    );

    test('a failed follow-up cannot reopen a process already waiting on settlement', () async {
      owner.restore([_row('a')], [games.first]);
      final row = owner.sessions['a']!;
      final poll = owner.checkRecovery();
      runtime.recoveryChecks.last.complete([
        SessionRecoveryResult.ended(
          runtime.recoveryTargets.last.single,
          settled: false,
        ),
      ]);
      await poll;
      final retry = owner.checkRecovery();
      runtime.recoveryChecks.last.completeError('temporary error');
      await expectLater(retry, throwsA('temporary error'));
      expect(row.stageText, t.transfers.settlementPending);
      expect(row.gamePid, isNull);
      final stale = owner.checkRecovery();
      runtime.recoveryChecks.last.complete([
        SessionRecoveryResult.running(
          runtime.recoveryTargets.last.single,
          games.first,
        ),
      ]);
      await stale;
      expect(row.stageText, t.transfers.settlementPending);
      expect(row.gamePid, isNull);
      final done = owner.checkRecovery();
      runtime.recoveryChecks.last.complete([
        SessionRecoveryResult.ended(runtime.recoveryTargets.last.single),
      ]);
      await done;
      expect(owner.sessions, isEmpty);
    });

    test(
      'a failed stop restores controls without ending the attempt',
      () async {
        final session = owner.open(_row('stop'), player, false)!;
        runtime.launches.single.add(_event(Stage.assets));
        await pumpEventQueue();
        final stopping = owner.requestStop(session, SessionStop.pause);
        expect(session.stopping, SessionStop.pause);
        runtime.stops.single.complete(false);
        expect(await stopping, isFalse);
        expect(session.stopping, isNull);
        expect(session.paused, isFalse);
        expect(owner.isCurrent(session), isTrue);
        expect(session.canPause, isTrue);
        expect(settled, isEmpty);
        await runtime.launches.single.close();
      },
    );

    test(
      'pause, cancel and retry remain independent across queued sessions',
      () async {
        final left = owner.open(_row('left'), player, false)!;
        final right = owner.open(_row('right'), player, false)!;
        runtime.launches.single.add(_event(Stage.assets));
        await pumpEventQueue();
        final pause = owner.requestStop(left, SessionStop.pause);
        runtime.stops.single.complete(true);
        expect(await pause, isTrue);
        await runtime.launches.first.close();
        await pumpEventQueue();
        expect(left.paused, isTrue);
        expect(right.preparing, isTrue);
        expect(runtime.launches, hasLength(2));

        runtime.launches.last.add(_event(Stage.assets));
        await pumpEventQueue();
        final cancel = owner.requestStop(right, SessionStop.cancel);
        runtime.stops.last.complete(true);
        expect(await cancel, isTrue);
        await runtime.launches[1].close();
        await pumpEventQueue();
        expect(owner.sessions.containsKey('right'), isFalse);
        expect(owner.sessions['left'], same(left));
        expect(owner.restart(left), isTrue);
        expect(runtime.launches, hasLength(3));
        runtime.launches.last.add(_running(93));
        await pumpEventQueue();
        expect(left.gamePid, 93);
        await runtime.launches.last.close();
      },
    );

    test(
      'stale stop callback cannot mutate a restarted attempt on the same row',
      () async {
        final session = owner.open(_row('same'), player, false)!;
        runtime.launches.single.add(_event(Stage.assets));
        await pumpEventQueue();
        final oldStop = owner.requestStop(session, SessionStop.pause);
        owner.finish(session, 'failed independently');
        expect(owner.restart(session), isTrue);
        expect(runtime.launches, hasLength(2));
        runtime.stops.single.complete(false);
        expect(await oldStop, isFalse);
        expect(session.preparing, isTrue);
        expect(session.failure, isNull);
        expect(session.stopping, isNull);
        runtime.launches.first.add(_running(91));
        await pumpEventQueue();
        expect(session.progress, isNull);
        runtime.launches.last.add(_running(92));
        await pumpEventQueue();
        expect(session.gamePid, 92);
        await runtime.launches.first.close();
        await runtime.launches.last.close();
      },
    );

    test(
      'an id-only damaged record stays blocked and remains recheckable',
      () async {
        final row = _row('damaged');
        owner.restoreUnconfirmed([row], const [(id: 'damaged', attempt: null)]);
        final session = owner.sessions['damaged']!;
        expect(session.title, row.name);
        expect(session.temporarilyUnconfirmed, isTrue);
        expect(session.running, isFalse);
        expect(session.preparing, isFalse);
        expect(session.removable, isFalse);
        expect(session.canPause, isFalse);
        expect(session.canCancel, isFalse);
        expect(session.gamePid, isNull);
        expect(session.stageText, t.transfers.unconfirmed);

        final first = owner.checkRecovery();
        final idOnly = runtime.recoveryTargets.single.single;
        expect(idOnly.attempt, isNull);
        expect(idOnly.game, isNull);
        runtime.recoveryChecks.single.complete([
          SessionRecoveryResult.temporarilyUnconfirmed(idOnly),
        ]);
        await first;
        expect(owner.sessions['damaged'], same(session));

        const repaired = SessionProcess(
          id: 'damaged',
          attempt: 'recovered-attempt',
          pid: 88,
          started: 808,
          demo: false,
        );
        final recheck = owner.checkRecovery();
        final retry = runtime.recoveryTargets.last.single;
        runtime.recoveryChecks.last.complete([
          SessionRecoveryResult.running(retry, repaired),
        ]);
        await recheck;
        expect(session.recovered, repaired);
        expect(session.gamePid, 88);
        expect(session.temporarilyUnconfirmed, isFalse);
      },
    );

    test('an unchanged owned probe preserves Progress identity and does not rebuild', () async {
      owner.restore([_row('a')], games);
      final session = owner.sessions['a']!;
      final progress = session.progress;
      final check = owner.checkRecovery();
      final target = runtime.recoveryTargets.single.single;
      runtime.recoveryChecks.single.complete([
        SessionRecoveryResult.running(target, games.first),
      ]);
      await check;
      expect(session.progress, same(progress));
      expect(session.recovered, same(games.first));
      expect(changes, 0);
    });

    test('temporary recovery loss blocks control and later regains the same attempt', () async {
      owner.restore([_row('a')], games);
      final session = owner.sessions['a']!;
      final confirmedProgress = session.progress;
      owner.select(session);
      final firstCheck = owner.checkRecovery();
      final target = runtime.recoveryTargets.single.single;
      runtime.recoveryChecks.single.complete([
        SessionRecoveryResult.temporarilyUnconfirmed(target),
      ]);
      await firstCheck;
      expect(session.temporarilyUnconfirmed, isTrue);
      expect(
        session.progress?.pid,
        41,
        reason: 'last confirmed state is retained',
      );
      expect(
        session.gamePid,
        isNull,
        reason: 'keyboard and window control are fenced',
      );
      expect(session.canPause, isFalse);
      expect(session.canCancel, isFalse);
      expect(session.removable, isFalse);
      expect(owner.canRestart(session), isFalse);
      owner.close(session);
      expect(owner.sessions['a'], same(session));
      expect(owner.focused, same(session));

      final secondCheck = owner.checkRecovery();
      final sameAttempt = runtime.recoveryTargets.last.single;
      expect(sameAttempt.attempt, target.attempt);
      runtime.recoveryChecks.last.complete([
        SessionRecoveryResult.running(sameAttempt, games.first),
      ]);
      await secondCheck;
      expect(session.temporarilyUnconfirmed, isFalse);
      expect(session.progress, same(confirmedProgress));
      expect(session.gamePid, 41);
      expect(owner.focused, same(session));
    });

    test(
      'an older poll cannot overwrite a newer result for the same attempt',
      () async {
        owner.restore([_row('a')], games);
        final session = owner.sessions['a']!;
        final older = owner.checkRecovery();
        final oldTarget = runtime.recoveryTargets.single.single;
        final newer = owner.checkRecovery();
        final newTarget = runtime.recoveryTargets.last.single;
        runtime.recoveryChecks.last.complete([
          SessionRecoveryResult.running(newTarget, games.first),
        ]);
        await newer;
        runtime.recoveryChecks.first.complete([
          SessionRecoveryResult.temporarilyUnconfirmed(oldTarget),
        ]);
        await older;
        expect(session.temporarilyUnconfirmed, isFalse);
        expect(session.gamePid, 41);
        expect(changes, 0);
      },
    );

    test(
      'old recovery poll and reused PID cannot affect a replacement',
      () async {
        owner.restore([_row('a')], games);
        final old = owner.sessions['a']!;
        final poll = owner.checkRecovery();
        final oldTarget = runtime.recoveryTargets.single.single;
        const replacementGame = SessionProcess(
          id: 'a',
          attempt: 'replacement-a',
          pid: 41,
          started: 999,
          demo: false,
        );
        owner.disconnected(old, [replacementGame]);
        final replacement = owner.sessions['a']!;
        expect(replacement, isNot(same(old)));
        expect(replacement.gamePid, 41);
        runtime.recoveryChecks.single.complete([
          SessionRecoveryResult.ended(oldTarget),
        ]);
        await poll;
        expect(owner.sessions['a'], same(replacement));
        expect(replacement.gamePid, 41);

        final replacementPoll = owner.checkRecovery();
        final replacementTarget = runtime.recoveryTargets.last.single;
        runtime.recoveryChecks.last.complete([
          SessionRecoveryResult.running(replacementTarget, games.first),
        ]);
        await replacementPoll;
        expect(
          replacement.temporarilyUnconfirmed,
          isTrue,
          reason: 'a different start identity cannot confirm a reused PID',
        );
        expect(replacement.gamePid, isNull);
      },
    );

    test(
      'confirmed old end attaches a concurrent replacement without cleanup',
      () async {
        owner.restore([_row('b')], games);
        final old = owner.sessions['b']!;
        final poll = owner.checkRecovery();
        final target = runtime.recoveryTargets.single.single;
        const replacement = SessionProcess(
          id: 'b',
          attempt: 'replacement-b',
          pid: 42,
          started: 1001,
          demo: true,
        );
        runtime.recoveryChecks.single.complete([
          SessionRecoveryResult.ended(target, replacement: replacement),
        ]);
        await poll;
        final current = owner.sessions['b']!;
        expect(current, isNot(same(old)));
        expect(current.recovered, replacement);
        expect(current.gamePid, 42);
      },
    );

    test('only a settled confirmed end cleans a recovered session', () async {
      owner.restore([_row('b')], games);
      final client = owner.sessions['b']!;
      final uncertain = owner.checkRecovery();
      final target = runtime.recoveryTargets.single.single;
      runtime.recoveryChecks.single.complete([
        SessionRecoveryResult.temporarilyUnconfirmed(target),
      ]);
      await uncertain;
      expect(owner.sessions['b'], same(client));

      final pendingEnd = owner.checkRecovery();
      final pendingTarget = runtime.recoveryTargets.last.single;
      runtime.recoveryChecks.last.complete([
        SessionRecoveryResult.ended(pendingTarget, settled: false),
      ]);
      await pendingEnd;
      expect(owner.sessions['b'], same(client));
      expect(client.temporarilyUnconfirmed, isTrue);

      final ended = owner.checkRecovery();
      final settledTarget = runtime.recoveryTargets.last.single;
      runtime.recoveryChecks.last.complete([
        SessionRecoveryResult.ended(settledTarget),
      ]);
      await ended;
      expect(owner.sessions, isEmpty);
    });

    test(
      'dispose fences launch, stop, recovery and settlement callbacks',
      () async {
        final session = owner.open(_row('dispose'), player, false)!;
        runtime.launches.single.add(_event(Stage.assets));
        await pumpEventQueue();
        final progress = session.progress;
        final stop = owner.requestStop(session, SessionStop.pause);
        expect(runtime.stops, hasLength(1));
        changes = 0;
        owner.dispose();
        runtime.launches.single.add(_running(77));
        runtime.stops.single.complete(false);
        expect(await stop, isFalse);
        await runtime.launches.single.close();
        await pumpEventQueue();
        expect(session.progress, same(progress));
        expect(changes, 0);
        expect(settled, isEmpty);

        final recoveredRuntime = _Runtime();
        var recoveredChanges = 0;
        final recoveredOwner = SessionOwner(
          runtime: recoveredRuntime,
          changed: () => recoveredChanges++,
          failureMessage: (failure) => failure.toString(),
        );
        recoveredOwner.restore([_row('a')], games);
        final recovered = recoveredOwner.sessions['a']!;
        final check = recoveredOwner.checkRecovery();
        final target = recoveredRuntime.recoveryTargets.single.single;
        recoveredOwner.dispose();
        recoveredRuntime.recoveryChecks.single.complete([
          SessionRecoveryResult.temporarilyUnconfirmed(target),
        ]);
        await check;
        expect(recovered.temporarilyUnconfirmed, isFalse);
        expect(recoveredChanges, 0);
      },
    );

    test('source state and anchors restore independently after interleaved sessions', () async {
      owner.select(LauncherPage.library);
      owner.resources.show(ResourceKind.worlds);
      owner.resources[ResourceKind.worlds]
        ..query = 'first'
        ..anchor = (id: 'first-world', offset: 12);
      final first = owner.open(_row('source-a'), player, false)!;
      runtime.launches.single.add(_running(201));
      await pumpEventQueue();

      owner.select(LauncherPage.library);
      owner.resources.show(ResourceKind.servers);
      owner.resources[ResourceKind.servers]
        ..query = 'second'
        ..anchor = (id: 'second-server', offset: 24);
      owner.open(_row('source-b'), player, false)!;
      runtime.launches.last.add(_running(202));
      await pumpEventQueue();

      owner.select(first);
      await runtime.launches.last.close();
      await pumpEventQueue();
      expect(owner.focused, same(first));
      await runtime.launches.first.close();
      await pumpEventQueue();
      expect(owner.page, LauncherPage.library);
      expect(owner.resources.section, ResourceKind.worlds);
      expect(owner.resources[ResourceKind.worlds].query, 'first');
      expect(owner.resources[ResourceKind.worlds].anchor, (
        id: 'first-world',
        offset: 12,
      ));
    });
  });
}
