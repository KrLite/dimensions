part of 'main.dart';

sealed class SessionDestination {}

enum LauncherPage implements SessionDestination { home, library, projects }

enum SessionStop { pause, cancel }

enum LaunchMode { online, offline, demo, verify }

enum SessionRecoveryState {
  confirmed,
  temporarilyUnconfirmed,
  settlementPending,
}

final class SessionProcess {
  const SessionProcess({
    required this.id,
    required this.attempt,
    required this.pid,
    required this.started,
    required this.demo,
  });

  static SessionProcess? fromProbe(SessionProbe probe) {
    final attempt = probe.attempt;
    final pid = probe.pid;
    final started = probe.started;
    final demo = probe.demo;
    if (probe.ownership != SessionOwnership.owned ||
        attempt == null ||
        pid == null ||
        pid <= 0 ||
        started == null ||
        started <= 0 ||
        demo == null) {
      return null;
    }
    return SessionProcess(
      id: probe.id,
      attempt: attempt,
      pid: pid,
      started: started,
      demo: demo,
    );
  }

  final String id;
  final String attempt;
  final int pid;
  final int started;
  final bool demo;
}

abstract interface class SessionRuntime {
  Stream<Progress> launchEvents(GameSession session);

  Future<bool> stop(GameSession session);

  /// Adapts the bridge recovery protocol without coupling this module to its
  /// generated types. Every result must echo one of [targets].
  Future<List<SessionRecoveryResult>> recover(
    List<SessionRecoveryTarget> targets,
  );
}

final class SessionRecoveryTarget {
  const SessionRecoveryTarget({
    required this.session,
    required this.generation,
    required this.attempt,
    required this.check,
    required this.game,
  });

  final GameSession session;
  final Object generation;
  final String? attempt;
  final Object check;
  final SessionProcess? game;
}

enum SessionRecoveryDisposition { running, temporarilyUnconfirmed, ended }

final class SessionRecoveryResult {
  const SessionRecoveryResult._(
    this.target,
    this.disposition,
    this.game,
    this.settled,
  );

  factory SessionRecoveryResult.running(
    SessionRecoveryTarget target,
    SessionProcess game,
  ) => SessionRecoveryResult._(
    target,
    SessionRecoveryDisposition.running,
    game,
    false,
  );

  factory SessionRecoveryResult.temporarilyUnconfirmed(
    SessionRecoveryTarget target,
  ) => SessionRecoveryResult._(
    target,
    SessionRecoveryDisposition.temporarilyUnconfirmed,
    null,
    false,
  );

  factory SessionRecoveryResult.ended(
    SessionRecoveryTarget target, {
    SessionProcess? replacement,
    bool settled = true,
  }) => SessionRecoveryResult._(
    target,
    SessionRecoveryDisposition.ended,
    replacement,
    settled,
  );

  final SessionRecoveryTarget target;
  final SessionRecoveryDisposition disposition;
  final SessionProcess? game;
  final bool settled;
}

class GameSession implements SessionDestination {
  GameSession(
    this.row,
    this.title,
    this.account,
    this.mirror,
    this.mode, {
    this.server,
    this.world,
    this.worldName,
  });
  final String? server;
  final WorldTarget? world;
  final String? worldName;
  LibrarySession? origin;
  // Recovered ordinary games don't report whether they launched offline.
  final LaunchMode? mode;
  SessionProcess? recovered;
  GameLink? link;
  String? recoveryAttempt;
  SessionRecoveryState recoveryState = SessionRecoveryState.confirmed;
  bool get temporarilyUnconfirmed =>
      recoveryState != SessionRecoveryState.confirmed;
  bool get verify => mode == LaunchMode.verify;
  bool get demo => mode == LaunchMode.demo;
  bool get offline => mode == LaunchMode.offline;
  String? get modeLabel => switch (mode) {
    LaunchMode.offline => t.library.playOffline,
    LaunchMode.online when account?.local == true => t.accounts.offlineAccount,
    LaunchMode.demo => t.sessions.demo,
    _ => null,
  };

  final Instance row;
  final String title;
  final Profile? account;
  final bool mirror;
  Progress? progress;
  String? failure;
  String? pendingFailure;
  FocusNode? returnFocus;
  bool returnedToSource = false;
  SessionStop? stopping;
  Future<void>? stopRequest;
  bool queued = true, paused = false;
  bool _repair = false;
  bool get needsFiles =>
      failure != null && progress?.stage == Stage.missingFiles;

  bool get running => failure == null && progress?.stage == Stage.running;
  int? get gamePid => !temporarilyUnconfirmed && running && progress!.pid > 0
      ? progress!.pid
      : null;
  bool get removable =>
      !temporarilyUnconfirmed && (queued || paused || failure != null);
  bool get preparing => !temporarilyUnconfirmed && !running && !removable;
  bool get canCancel =>
      !temporarilyUnconfirmed &&
      preparing &&
      progress != null &&
      progress!.stage != Stage.starting;
  bool get canPause => canCancel && progress!.stage != Stage.authorizing;

  String get stageText {
    if (recoveryState == SessionRecoveryState.settlementPending) {
      return t.transfers.settlementPending;
    }
    if (temporarilyUnconfirmed) return t.transfers.unconfirmed;
    if (needsFiles) return t.sessions.missingFiles;
    if (failure != null) return t.sessions.failed;
    if (paused) return t.sessions.paused;
    if (queued) return t.sessions.queued;
    if (stopping == SessionStop.pause) return t.sessions.pausing;
    if (stopping == SessionStop.cancel) return t.common.cancelling;
    return switch (progress?.stage) {
      Stage.java => t.sessions.preparingJava,
      Stage.libraries => t.sessions.checkingLibraries,
      Stage.assets => t.sessions.checkingAssets,
      Stage.authorizing => t.sessions.verifyingAccount,
      Stage.starting => t.sessions.startingMinecraft,
      Stage.running when recovered != null => t.sessions.recovered,
      Stage.running => switch (link) {
        GameLink.background => t.sessions.background,
        GameLink.disconnected => t.sessions.returnUnavailable,
        GameLink.foreground || null => t.sessions.running,
      },
      Stage.metadata || Stage.missingFiles || null => t.sessions.preparing,
    };
  }

  String? get percent {
    final event = progress;
    if (event == null || event.total <= 0 || !preparing || stopping != null) {
      return null;
    }
    return '${event.verified * 100 ~/ event.total}%';
  }

  String get indicator {
    if (!preparing || stopping != null) return stageText;
    return percent ??
        switch (progress?.stage) {
          Stage.java => 'Java',
          Stage.libraries => t.sessions.libraries,
          Stage.assets => t.sessions.assets,
          Stage.authorizing => t.sessions.verifying,
          Stage.starting => t.sessions.starting,
          _ => stageText,
        };
  }
}

class SessionTabs {
  SessionTabs({this.start});
  final ValueChanged<GameSession>? start;
  final sessions = <String, GameSession>{};
  final resources = ResourceLibraryState();
  LauncherPage launcher = LauncherPage.home;
  GameSession? focused;
  SessionDestination get page => focused ?? launcher;
  bool get preparing => sessions.values.any((s) => s.preparing);
  bool get needsRecoveryCheck => sessions.values.any(
    (session) => session.recovered != null || session.temporarilyUnconfirmed,
  );

  bool isCurrent(GameSession session) => sessions[session.row.id] == session;
  bool ownsGame(GameSession session, int pid) =>
      isCurrent(session) && session.gamePid == pid;

  GameSession? nextRunning({required bool reverse}) {
    GameSession? first, previous;
    for (final session in sessions.values) {
      if (session.gamePid == null) continue;
      if (previous != null) {
        if (reverse && session == focused) return previous;
        if (!reverse && previous == focused) return session;
      }
      first ??= session;
      previous = session;
    }
    return reverse ? previous : first;
  }

  bool select(SessionDestination next) {
    switch (next) {
      case LauncherPage():
        launcher = next;
        focused = null;
        resources.show(null);
      case GameSession():
        if (!isCurrent(next)) return false;
        focused = next;
        if (next.origin case final origin?) {
          resources.focusSession(origin);
        } else {
          resources.show(null);
        }
    }
    return true;
  }

  String titleFor(Instance row) {
    var title = row.name;
    var number = 1;
    while (sessions.values.any((s) => s.title == title)) {
      title = '${row.name} (${++number})';
    }
    return title;
  }

  void restore(List<Instance> rows, Iterable<SessionProcess> games) {
    for (final row in rows) {
      if (row.archived || sessions.containsKey(row.id)) continue;
      final game = games.where((g) => g.id == row.id).firstOrNull;
      if (game != null) _attach(row, game);
    }
  }

  void restoreUnconfirmed(
    List<Instance> rows,
    Iterable<({String id, String? attempt})> records,
  ) {
    for (final record in records) {
      final row = rows
          .where((candidate) => candidate.id == record.id)
          .firstOrNull;
      if (row == null || row.archived || sessions.containsKey(row.id)) continue;
      final session = GameSession(row, titleFor(row), null, false, null)
        ..queued = false
        ..recoveryAttempt = record.attempt
        ..recoveryState = SessionRecoveryState.temporarilyUnconfirmed;
      sessions[row.id] = session;
      attached(session);
    }
  }

  void _attach(Instance row, SessionProcess game) {
    final previous = sessions[row.id];
    final session =
        GameSession(
            row,
            previous?.title ?? titleFor(row),
            null,
            false,
            game.demo ? LaunchMode.demo : null,
          )
          ..queued = false
          ..recovered = game
          ..recoveryAttempt = game.attempt
          ..progress = Progress(
            stage: Stage.running,
            attempt: game.attempt,
            verified: 0,
            total: 0,
            pid: game.pid,
            speed: 0,
            remaining: 0,
          );
    if (previous != null) removed(previous);
    sessions[row.id] = session;
    attached(session);
    if (previous != null) {
      session.origin = previous.origin;
      session.returnFocus = previous.returnFocus;
      if (focused == previous) focused = session;
    }
  }

  void disconnected(GameSession session, Iterable<SessionProcess> games) {
    if (!isCurrent(session)) return;
    final next = games.where((game) => game.id == session.row.id).firstOrNull;
    if (next == null) {
      _remove(session);
    } else {
      // A different process already owns the instance. Keep the replacement.
      _attach(session.row, next);
    }
  }

  void _advance() {
    if (preparing) return;
    for (final session in sessions.values) {
      if (!session.queued) continue;
      session.queued = false;
      begin(session);
      return;
    }
  }

  void begin(GameSession session) => start?.call(session);

  void attached(GameSession session) {}

  void removed(GameSession session) {}

  void progress(GameSession session, Progress event) {
    session.progress = event;
    // The runtime holds the preparation lock until the child is running.
    if (event.stage == Stage.running) {
      if (session.origin case final origin?) resources.markRunning(origin);
      _advance();
    }
  }

  GameSession? open(
    Instance row,
    Profile? account,
    bool mirror, {
    LaunchMode mode = LaunchMode.online,
    String? server,
    WorldTarget? world,
    String? worldName,
    VoidCallback? onMissingAccount,
  }) {
    final existing = sessions[row.id];
    if (existing != null &&
        (existing.failure == null ||
            (mode != LaunchMode.verify &&
                existing.mode == mode &&
                existing.server == server &&
                existing.world?.worldId == world?.worldId))) {
      select(existing);
      return null;
    }
    final needsAccount =
        mode == LaunchMode.online || mode == LaunchMode.offline;
    if (needsAccount && account == null) {
      onMissingAccount?.call();
      return null;
    }
    final title = existing?.title ?? titleFor(row);
    final session = GameSession(
      row,
      title,
      needsAccount ? account : null,
      mirror,
      mode,
      server: server,
      world: world,
      worldName: worldName,
    );
    if (existing?.origin case final old?) resources.dismissFailure(old);
    if (existing != null) removed(existing);
    if (launcher == LauncherPage.library && resources.section != null) {
      session.origin = resources.startSession(row.id);
    }
    sessions[row.id] = session;
    select(session);
    _advance();
    return session;
  }

  bool canRestart(GameSession session) =>
      isCurrent(session) &&
      !session.temporarilyUnconfirmed &&
      (session.paused || session.failure != null);

  bool restart(GameSession session, {bool repair = false}) {
    if (!canRestart(session) || repair != session.needsFiles) return false;
    session._repair = repair;
    if (session.failure != null) {
      if (session.origin case final old?) session.origin = resources.retry(old);
      select(session);
    }
    session.failure = null;
    session.paused = false;
    session.progress = null;
    session.stopRequest = null;
    session.queued = true;
    _advance();
    return true;
  }

  void close(GameSession session) {
    if (!isCurrent(session) || !session.removable) return;
    _remove(session);
  }

  void _remove(GameSession session) {
    if (!isCurrent(session)) return;
    session.returnedToSource = focused == session && session.origin != null;
    sessions.remove(session.row.id);
    removed(session);
    if (session.origin case final origin?) {
      if (session.failure == null) {
        resources.finish(origin);
      } else {
        resources.dismissFailure(origin);
      }
      if (session.returnedToSource) {
        launcher = resources.section != null
            ? LauncherPage.library
            : LauncherPage.home;
      }
    }
    if (focused == session) focused = null;
  }

  void finish(GameSession session, String? failure) {
    if (!isCurrent(session) || session.temporarilyUnconfirmed) return;
    if (session.stopping == SessionStop.pause) {
      session.paused = true;
      session.stopping = null;
      session.stopRequest = null;
    } else if (session.stopping == SessionStop.cancel || failure == null) {
      _remove(session);
    } else {
      session.failure = failure;
      if (session.origin case final origin?) resources.fail(origin, failure);
    }
    _advance();
  }
}

final class SessionOwner extends SessionTabs {
  SessionOwner({
    required this.runtime,
    required this.changed,
    required this.failureMessage,
    this.settled,
  });

  final SessionRuntime runtime;
  final VoidCallback changed;
  final String Function(Object failure) failureMessage;
  final void Function(GameSession session, String? failure)? settled;
  final _attempts = <GameSession, Object>{};
  final _latestRecoveryChecks = <Object, Object>{};
  bool _disposed = false;

  bool _owns(GameSession session, Object attempt) =>
      !_disposed &&
      isCurrent(session) &&
      identical(_attempts[session], attempt);

  void _notify() {
    if (!_disposed) changed();
  }

  void dispose() {
    _disposed = true;
    _attempts.clear();
    _latestRecoveryChecks.clear();
  }

  @override
  void begin(GameSession session) {
    if (_disposed) return;
    final attempt = Object();
    _attempts[session] = attempt;
    session.recoveryState = SessionRecoveryState.confirmed;
    session.recoveryAttempt = null;
    session.recovered = null;
    session.link = null;
    unawaited(_launch(session, attempt));
  }

  @override
  void attached(GameSession session) {
    _attempts[session] = Object();
  }

  @override
  void removed(GameSession session) {
    final attempt = _attempts.remove(session);
    if (attempt != null) _latestRecoveryChecks.remove(attempt);
  }

  Future<void> _launch(GameSession session, Object attempt) async {
    String? failure;
    try {
      await for (final event in runtime.launchEvents(session)) {
        if (!_owns(session, attempt)) return;
        if (session.recoveryAttempt != null) continue;
        if (event.stage == Stage.running) {
          session.recoveryAttempt = event.attempt;
        }
        if (event.stage == Stage.missingFiles) {
          session.progress = event;
          failure = session.offline || session.account?.local == true
              ? t.sessions.repairOffline
              : t.sessions.repairOnce;
          continue;
        }
        progress(session, event);
        _notify();
      }
    } catch (error) {
      failure = failureMessage(error);
    }
    if (!_owns(session, attempt)) return;
    if (session.stopRequest case final request?) {
      try {
        await request;
      } catch (_) {
        // The caller observes stop failures. Launch settlement depends only on
        // the launch stream and the still-current attempt.
      }
    }
    if (!_owns(session, attempt)) return;
    // A lost stream is not proof of process exit. Let the authority settle
    // this attempt before exposing a retry.
    if (failure != null && session.recoveryAttempt != null) {
      session.recoveryState = SessionRecoveryState.temporarilyUnconfirmed;
      session.pendingFailure = failure;
      _notify();
      return;
    }
    if (session.temporarilyUnconfirmed) return;
    super.finish(session, failure);
    settled?.call(session, failure);
    _notify();
  }

  bool canRequestStop(GameSession session, SessionStop action) =>
      !_disposed &&
      isCurrent(session) &&
      !session.temporarilyUnconfirmed &&
      session.stopping == null &&
      (action == SessionStop.pause ? session.canPause : session.canCancel);

  Future<bool> requestStop(GameSession session, SessionStop action) {
    if (!canRequestStop(session, action)) return Future.value(false);
    final attempt = _attempts[session]!;
    session.stopping = action;
    final request = _stop(session, attempt);
    session.stopRequest = request;
    _notify();
    return request;
  }

  Future<bool> _stop(GameSession session, Object attempt) async {
    var accepted = false;
    try {
      accepted = await runtime.stop(session);
      return accepted;
    } finally {
      if (!accepted && _owns(session, attempt)) {
        session.stopping = null;
        session.stopRequest = null;
        _notify();
      }
    }
  }

  void restoreProbes(List<Instance> rows, List<SessionProbe> probes) {
    restore(rows, probes.map(SessionProcess.fromProbe).nonNulls);
    for (final p in probes) {
      if (p.ownership == SessionOwnership.ended &&
          p.settlement == SessionSettlement.settled) {
        continue;
      }
      if (sessions.containsKey(p.id)) continue;
      restoreUnconfirmed(rows, [(id: p.id, attempt: p.attempt)]);
      if (p.ownership == SessionOwnership.ended) {
        sessions[p.id]?.recoveryState = SessionRecoveryState.settlementPending;
      }
    }
  }

  Future<SessionProcess?> verifyWindow(GameSession session, int pid) async {
    final attempt = _attempts[session];
    if (attempt == null ||
        !ownsGame(session, pid) ||
        session.recoveryAttempt == null) {
      return null;
    }
    final target = SessionRecoveryTarget(
      session: session,
      generation: attempt,
      attempt: session.recoveryAttempt,
      check: Object(),
      game: session.recovered,
    );
    _latestRecoveryChecks[attempt] = target.check;
    final result = (await _probe([target])).single;
    if (!_owns(session, attempt) ||
        !identical(_latestRecoveryChecks[attempt], target.check) ||
        !ownsGame(session, pid)) {
      return null;
    }
    final owned = result.game;
    if (result.disposition == SessionRecoveryDisposition.running &&
        owned != null &&
        owned.pid == pid &&
        _canConfirm(target, owned)) {
      return owned;
    }
    session.recoveryState = SessionRecoveryState.temporarilyUnconfirmed;
    _notify();
    return null;
  }

  Future<List<SessionRecoveryResult>> _probe(
    List<SessionRecoveryTarget> targets,
  ) async {
    try {
      return await runtime.recover(List.unmodifiable(targets));
    } catch (_) {
      for (final target in targets) {
        if (_owns(target.session, target.generation) &&
            identical(_latestRecoveryChecks[target.generation], target.check) &&
            !target.session.temporarilyUnconfirmed) {
          target.session.recoveryState =
              SessionRecoveryState.temporarilyUnconfirmed;
        }
      }
      _notify();
      rethrow;
    }
  }

  Future<void> checkRecovery() async {
    if (_disposed) return;
    final targets = <SessionRecoveryTarget>[];
    for (final session in sessions.values) {
      final game = session.recovered;
      final attempt = _attempts[session];
      if ((game == null && !session.temporarilyUnconfirmed) ||
          attempt == null) {
        continue;
      }
      final check = Object();
      _latestRecoveryChecks[attempt] = check;
      targets.add(
        SessionRecoveryTarget(
          session: session,
          generation: attempt,
          attempt: session.recoveryAttempt,
          check: check,
          game: game,
        ),
      );
    }
    if (targets.isEmpty) return;
    final results = await _probe(targets);
    if (_disposed) return;
    var didChange = false;
    for (final result in results) {
      final target = result.target;
      final session = target.session;
      if (!_owns(session, target.generation) ||
          !identical(_latestRecoveryChecks[target.generation], target.check)) {
        continue;
      }
      switch (result.disposition) {
        case SessionRecoveryDisposition.running:
          if (session.recoveryState == SessionRecoveryState.settlementPending) {
            continue;
          }
          final game = result.game!;
          if (!_canConfirm(target, game)) {
            if (!session.temporarilyUnconfirmed) {
              session.recoveryState =
                  SessionRecoveryState.temporarilyUnconfirmed;
              didChange = true;
            }
            continue;
          }
          if (session.recovered == null) {
            session.recovered = game;
            session.recoveryAttempt = game.attempt;
            if (session.progress?.attempt != game.attempt ||
                session.progress?.pid != game.pid) {
              session.progress = Progress(
                stage: Stage.running,
                attempt: game.attempt,
                verified: 0,
                total: 0,
                pid: game.pid,
                speed: 0,
                remaining: 0,
              );
            }
            didChange = true;
          }
          if (session.temporarilyUnconfirmed) {
            session.pendingFailure = null;
            session.recoveryState = SessionRecoveryState.confirmed;
            didChange = true;
          }
        case SessionRecoveryDisposition.temporarilyUnconfirmed:
          if (!session.temporarilyUnconfirmed) {
            session.recoveryState = SessionRecoveryState.temporarilyUnconfirmed;
            didChange = true;
          }
        case SessionRecoveryDisposition.ended:
          if (!result.settled) {
            if (session.recoveryState !=
                SessionRecoveryState.settlementPending) {
              session.recoveryState = SessionRecoveryState.settlementPending;
              didChange = true;
            }
            continue;
          }
          session.recoveryState = SessionRecoveryState.confirmed;
          final failed = session.pendingFailure;
          session.pendingFailure = null;
          if (result.game == null && failed != null) {
            session.recovered = null;
            super.finish(session, failed);
          } else {
            disconnected(session, [?result.game]);
          }
          if (result.game == null) settled?.call(session, failed);
          didChange = true;
      }
    }
    if (didChange) _notify();
  }

  static bool _canConfirm(SessionRecoveryTarget target, SessionProcess actual) {
    final expected = target.game;
    if (expected == null) {
      return actual.id == target.session.row.id &&
          (target.attempt == null || target.attempt == actual.attempt);
    }
    return expected.id == actual.id &&
        expected.attempt == actual.attempt &&
        expected.pid == actual.pid &&
        expected.started == actual.started &&
        expected.demo == actual.demo;
  }
}
