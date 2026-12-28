part of 'main.dart';

sealed class SessionDestination {}

enum LauncherPage implements SessionDestination { home, library, projects }

enum SessionStop { pause, cancel }

enum LaunchMode { online, offline, demo, verify }

class GameSession implements SessionDestination {
  GameSession(
    this.row,
    this.title,
    this.account,
    this.mirror,
    this.mode, {
    this.development = false,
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
  final bool development;
  RunningGame? recovered;
  bool get verify => mode == LaunchMode.verify;
  bool get demo => mode == LaunchMode.demo;
  bool get offline => mode == LaunchMode.offline;
  String? get modeLabel => switch (mode) {
    LaunchMode.offline => t.common.offline,
    LaunchMode.online when account?.local == true => t.common.offline,
    LaunchMode.demo => t.sessions.demo,
    _ => null,
  };

  final Instance row;
  final String title;
  final Profile? account;
  final bool mirror;
  Progress? progress;
  String? failure;
  SessionStop? stopping;
  Future<void>? stopRequest;
  bool queued = true, paused = false;

  bool get running => failure == null && progress?.stage == Stage.running;
  int? get gamePid => running && progress!.pid > 0 ? progress!.pid : null;
  bool get removable => queued || paused || failure != null;
  bool get preparing => !running && !removable;
  bool get canCancel =>
      preparing && progress != null && progress!.stage != Stage.starting;
  bool get canPause => canCancel && progress!.stage != Stage.authorizing;

  String get stageText {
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
      Stage.running => t.sessions.running,
      Stage.metadata || null => t.sessions.preparing,
    };
  }

  String? get percent {
    final event = progress;
    if (event == null || event.total <= 0 || !preparing || stopping != null) {
      return null;
    }
    return '${event.verified * 100 ~/ event.total}%';
  }

  String get clientStatus => switch (percent) {
    final value? => '$stageText $value',
    null => stageText,
  };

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
  SessionTabs({required this.start, required this.discard});
  final ValueChanged<GameSession> start;
  final ValueChanged<String> discard;
  final sessions = <String, GameSession>{};
  final resources = ResourceLibraryState();
  LauncherPage launcher = LauncherPage.home;
  GameSession? focused;
  SessionDestination get page => focused ?? launcher;
  bool get preparing => sessions.values.any((s) => s.preparing);
  Iterable<GameSession> get clients =>
      sessions.values.where((s) => s.development);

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

  void restore(
    List<Instance> rows,
    List<RunningGame> games, {
    bool development = false,
  }) {
    for (final row in rows) {
      if (row.archived || sessions.containsKey(row.id)) continue;
      final game = games.where((g) => g.id == row.id).firstOrNull;
      if (game != null) _attach(row, game, development);
    }
  }

  void _attach(Instance row, RunningGame game, bool development) {
    final previous = sessions[row.id];
    final session =
        GameSession(
            row,
            previous?.title ?? titleFor(row),
            null,
            false,
            game.demo
                ? LaunchMode.demo
                : development
                ? LaunchMode.offline
                : null,
            development: development,
          )
          ..queued = false
          ..recovered = game
          ..progress = Progress(
            stage: Stage.running,
            verified: 0,
            total: 0,
            pid: game.pid,
            speed: 0,
            remaining: 0,
          );
    sessions[row.id] = session;
    if (previous != null) {
      session.origin = previous.origin;
      if (focused == previous) focused = session;
    }
  }

  void disconnected(GameSession session, List<RunningGame> games) {
    if (!isCurrent(session)) return;
    final next = games.where((g) => g.id == session.row.id).firstOrNull;
    if (next == null) {
      close(session);
    } else {
      // A different process already owns the instance. Never discard it.
      _attach(session.row, next, session.development);
    }
  }

  void enqueue(List<Instance> clients, Profile? account, bool mirror) {
    final mode = account == null ? LaunchMode.demo : LaunchMode.offline;
    for (final row in clients) {
      sessions[row.id] = GameSession(
        row,
        titleFor(row),
        account,
        mirror,
        mode,
        development: true,
      );
    }
    _advance();
  }

  void _advance() {
    if (preparing) return;
    for (final session in sessions.values) {
      if (!session.queued) continue;
      session.queued = false;
      start(session);
      return;
    }
  }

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
    if (preparing) return null;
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
      (session.paused || session.failure != null) &&
      (session.development || !preparing);

  bool restart(GameSession session) {
    if (!canRestart(session)) return false;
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
    if (!isCurrent(session)) return;
    sessions.remove(session.row.id);
    if (session.origin case final origin?) {
      if (session.failure == null) {
        resources.finish(origin);
      } else {
        resources.dismissFailure(origin);
      }
      if (focused == session && resources.section != null) {
        launcher = LauncherPage.library;
      }
    }
    if (focused == session) {
      focused = session.development ? clients.firstOrNull : null;
    }
    if (session.development) discard(session.row.id);
  }

  void finish(GameSession session, String? failure) {
    if (session.stopping == SessionStop.pause) {
      session.paused = true;
      session.stopping = null;
      session.stopRequest = null;
    } else if (session.stopping == SessionStop.cancel || failure == null) {
      close(session);
    } else {
      session.failure = failure;
      if (session.origin case final origin?) resources.fail(origin, failure);
    }
    _advance();
  }
}
