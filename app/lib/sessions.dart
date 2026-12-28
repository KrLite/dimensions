part of 'main.dart';

sealed class _Destination {}

enum _Page implements _Destination {
  home,
  library,
  projects,
  downloads,
  settings,
}

enum _Stop { pause, cancel }

enum _LaunchMode { online, offline, demo, verify }

class _Session implements _Destination {
  _Session(
    this.row,
    this.title,
    this.account,
    this.mirror,
    this.mode, {
    this.development = false,
    this.server,
  });
  final String? server;
  // Recovered ordinary games don't report whether they launched offline.
  final _LaunchMode? mode;
  final bool development;
  RunningGame? recovered;
  bool get verify => mode == _LaunchMode.verify;
  bool get demo => mode == _LaunchMode.demo;
  bool get offline => mode == _LaunchMode.offline;
  String? get modeLabel => switch (mode) {
    _LaunchMode.offline => tr('Offline', '离线'),
    _LaunchMode.online when account?.local == true => tr('Offline', '离线'),
    _LaunchMode.demo => tr('Demo', '试玩'),
    _ => null,
  };

  final Instance row;
  final String title;
  final Profile? account;
  final bool mirror;
  Progress? progress;
  String? failure;
  _Stop? stopping;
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
    if (failure != null) return tr('Failed', '失败');
    if (paused) return tr('Paused', '已暂停');
    if (queued) return tr('Queued', '排队中');
    if (stopping == _Stop.pause) return tr('Pausing…', '正在暂停…');
    if (stopping == _Stop.cancel) return tr('Cancelling…', '正在取消…');
    return switch (progress?.stage) {
      Stage.java => tr('Preparing Java', '正在准备 Java'),
      Stage.libraries => tr('Checking libraries', '正在检查依赖库'),
      Stage.assets => tr('Checking assets', '正在检查资源'),
      Stage.authorizing => tr('Verifying account', '正在验证账户'),
      Stage.starting => tr('Starting Minecraft', '正在启动 Minecraft'),
      Stage.running => tr('Running', '运行中'),
      Stage.metadata || null => tr('Preparing', '准备中'),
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
    final value? => '$value · $stageText',
    null => stageText,
  };

  String get indicator {
    if (!preparing || stopping != null) return stageText;
    return percent ??
        switch (progress?.stage) {
          Stage.java => 'Java',
          Stage.libraries => tr('Libraries', '依赖库'),
          Stage.assets => tr('Assets', '资源'),
          Stage.authorizing => tr('Verifying', '验证中'),
          Stage.starting => tr('Starting', '启动中'),
          _ => stageText,
        };
  }
}

class _SessionTabs {
  _SessionTabs({required this.start, required this.discard});
  final ValueChanged<_Session> start;
  final ValueChanged<String> discard;
  final sessions = <String, _Session>{};
  _Page launcher = _Page.home;
  _Session? focused;
  String? _clientId;
  _Destination get page => focused ?? launcher;
  bool get preparing => sessions.values.any((s) => s.preparing);
  Iterable<_Session> get clients => sessions.values.where((s) => s.development);

  String get developerLabel {
    var count = 0, failed = 0;
    for (final client in clients) {
      count++;
      if (client.failure != null) failed++;
    }
    return failed == 0
        ? tr('Developer · $count', '开发会话 · $count')
        : tr('Dev · $failed/$count failed', '开发 · $failed/$count 失败');
  }

  Iterable<_Session> get topSessions sync* {
    var grouped = false;
    for (final session in sessions.values) {
      if (!session.development) {
        yield session;
      } else if (!grouped) {
        // Keep the tab at the first client's position, even when cycling.
        grouped = true;
        yield sessions[_clientId] ?? session;
      }
    }
  }

  bool isCurrent(_Session session) => sessions[session.row.id] == session;
  bool ownsGame(_Session session, int pid) =>
      isCurrent(session) && session.gamePid == pid;

  _Session? nextRunning({required bool reverse}) {
    _Session? first, previous;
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

  bool select(_Destination next) {
    switch (next) {
      case _Page():
        launcher = next;
        focused = null;
      case _Session():
        if (!isCurrent(next)) return false;
        if (next.development) _clientId = next.row.id;
        focused = next;
    }
    return true;
  }

  String titleFor(Instance row) {
    var title = row.name;
    var number = 1;
    while (sessions.values.any((s) => s.title == title)) {
      title = '${++number} · ${row.name}';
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
        _Session(
            row,
            previous?.title ?? titleFor(row),
            null,
            false,
            game.demo
                ? _LaunchMode.demo
                : development
                ? _LaunchMode.offline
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
    if (previous != null && focused == previous) focused = session;
  }

  void disconnected(_Session session, List<RunningGame> games) {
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
    final mode = account == null ? _LaunchMode.demo : _LaunchMode.offline;
    for (final row in clients) {
      sessions[row.id] = _Session(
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

  void progress(_Session session, Progress event) {
    session.progress = event;
    // The runtime holds the preparation lock until the child is running.
    if (event.stage == Stage.running) _advance();
  }

  _Session? open(
    Instance row,
    Profile? account,
    bool mirror, {
    _LaunchMode mode = _LaunchMode.online,
    String? server,
  }) {
    final existing = sessions[row.id];
    if (existing != null &&
        (existing.failure == null ||
            (mode != _LaunchMode.verify &&
                existing.mode == mode &&
                existing.server == server))) {
      select(existing);
      return null;
    }
    final needsAccount =
        mode == _LaunchMode.online || mode == _LaunchMode.offline;
    if (needsAccount && account == null) {
      select(_Page.settings);
      return null;
    }
    if (preparing) return null;
    final title = existing?.title ?? titleFor(row);
    final session = _Session(
      row,
      title,
      needsAccount ? account : null,
      mirror,
      mode,
      server: server,
    );
    sessions[row.id] = session;
    focused = session;
    _advance();
    return session;
  }

  bool canRestart(_Session session) =>
      isCurrent(session) &&
      (session.paused || session.failure != null) &&
      (session.development || !preparing);

  bool restart(_Session session) {
    if (!canRestart(session)) return false;
    if (session.failure != null) select(session);
    session.failure = null;
    session.paused = false;
    session.progress = null;
    session.stopRequest = null;
    session.queued = true;
    _advance();
    return true;
  }

  void close(_Session session) {
    if (!isCurrent(session)) return;
    sessions.remove(session.row.id);
    if (_clientId == session.row.id) _clientId = null;
    if (focused == session) {
      focused = session.development ? clients.firstOrNull : null;
    }
    if (session.development) discard(session.row.id);
  }

  void finish(_Session session, String? failure) {
    if (session.stopping == _Stop.pause) {
      session.paused = true;
      session.stopping = null;
      session.stopRequest = null;
    } else if (session.stopping == _Stop.cancel || failure == null) {
      close(session);
    } else {
      session.failure = failure;
    }
    _advance();
  }
}

bool _testSessionTabs() {
  Instance row(String id) => Instance(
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
  const player = Profile(
    id: 'player',
    name: 'Player',
    selected: true,
    local: false,
  );
  final started = <String>[];
  final discarded = <String>[];
  _SessionTabs newTabs() => _SessionTabs(
    start: (session) => started.add(session.row.id),
    discard: discarded.add,
  );
  final tabs = newTabs();
  Progress event(Stage stage, [int pid = 0]) => Progress(
    stage: stage,
    verified: 0,
    total: 0,
    pid: pid,
    speed: 0,
    remaining: 0,
  );
  Progress running(int pid) => event(Stage.running, pid);
  final game = tabs.open(row('a'), player, false)!;
  assert(game.account == player && !game.demo && !game.offline && !game.verify);
  assert(tabs.open(row('b'), player, false) == null);
  assert(tabs.nextRunning(reverse: false) == null);
  game.progress = running(0);
  assert(tabs.nextRunning(reverse: true) == null && !tabs.ownsGame(game, 0));
  game.progress = running(1);
  assert(tabs.nextRunning(reverse: true) == game && tabs.ownsGame(game, 1));
  final install = tabs.open(row('b'), player, true, mode: _LaunchMode.verify)!;
  assert(install.title != game.title);
  assert(tabs.open(row('a'), player, true) == null && tabs.focused == game);
  install.stopping = _Stop.pause;
  tabs.finish(install, null);
  assert(install.paused && !tabs.preparing && tabs.focused == game);
  final other = tabs.open(row('c'), player, false)!;
  assert(!tabs.restart(install));
  other.progress = const Progress(
    stage: Stage.assets,
    verified: 2,
    total: 5,
    pid: 0,
    speed: 0,
    remaining: 3,
  );
  assert(other.canPause && other.indicator == '40%');
  assert(other.clientStatus == '40% · ${tr('Checking assets', '正在检查资源')}');
  other.stopping = _Stop.pause;
  assert(other.clientStatus == tr('Pausing…', '正在暂停…'));
  tabs.finish(other, null);
  assert(tabs.restart(other) && other.account == player && !other.mirror);
  other.progress = running(2);
  final third = tabs.open(row('d'), player, false)!..progress = running(3);
  tabs.select(_Page.downloads);
  assert(tabs.nextRunning(reverse: false) == game);
  assert(tabs.nextRunning(reverse: true) == third);
  tabs.select(game);
  assert(tabs.nextRunning(reverse: false) == other);
  assert(tabs.nextRunning(reverse: true) == third);
  tabs.select(third);
  assert(tabs.nextRunning(reverse: false) == game);
  assert(tabs.nextRunning(reverse: true) == other);
  tabs.select(other);
  assert(tabs.nextRunning(reverse: false) == third);
  assert(tabs.nextRunning(reverse: true) == game);
  assert(!tabs.ownsGame(other, 1));
  tabs.finish(third, null);
  assert(tabs.restart(install) && install.account == null && install.mirror);
  assert(!tabs.restart(install));
  tabs.finish(game, 'crash');
  assert(!game.running && game.failure != null && tabs.focused == other);
  assert(!tabs.ownsGame(game, 1) && tabs.nextRunning(reverse: false) == other);
  tabs.close(game);
  install.stopping = _Stop.cancel;
  tabs.finish(install, null);
  assert(tabs.focused == other && tabs.sessions.length == 1);
  tabs.finish(other, null);
  assert(tabs.page == _Page.downloads && tabs.sessions.isEmpty);
  assert(!tabs.ownsGame(other, 2));
  final replacement = tabs.open(row('c'), player, false)!
    ..progress = running(2);
  assert(!tabs.select(other) && !tabs.ownsGame(other, 2));
  tabs.close(other);
  assert(tabs.focused == replacement && tabs.ownsGame(replacement, 2));
  tabs.finish(replacement, null);
  final failed = tabs.open(row('a'), player, false)!;
  tabs.finish(failed, 'crash');
  final repair = tabs.open(row('a'), player, false, mode: _LaunchMode.verify)!;
  assert(repair.verify && !repair.demo && !repair.offline);
  assert(repair.account == null && repair.preparing && tabs.focused == repair);
  tabs.finish(repair, null);
  final trial = tabs.open(row('b'), player, false, mode: _LaunchMode.demo)!;
  assert(
    !trial.verify && trial.demo && trial.account == null && !trial.offline,
  );
  tabs.finish(trial, null);
  assert(tabs.open(row('b'), null, false, mode: _LaunchMode.offline) == null);
  assert(tabs.page == _Page.settings && tabs.sessions.isEmpty);
  final offline = tabs.open(row('b'), player, true, mode: _LaunchMode.offline)!;
  assert(offline.offline && !offline.demo && !offline.verify);
  assert(offline.modeLabel == tr('Offline', '离线') && offline.account == player);
  tabs.finish(offline, 'failed');
  const alternate = Profile(
    id: 'other',
    name: 'Other',
    selected: true,
    local: true,
  );
  assert(
    tabs.open(row('b'), alternate, false, mode: _LaunchMode.offline) == null,
  );
  assert(tabs.restart(offline) && offline.account == player && offline.offline);
  assert(offline.mirror && offline.preparing);
  tabs.finish(offline, null);
  final firstJoin = tabs.open(row('b'), player, false, server: 'one.test')!;
  tabs.finish(firstJoin, 'unreachable');
  final nextJoin = tabs.open(row('b'), player, false, server: 'two.test')!;
  assert(nextJoin.server == 'two.test' && !tabs.restart(firstJoin));
  tabs.finish(nextJoin, 'unreachable');
  final menu = tabs.open(row('b'), player, false)!;
  assert(menu.server == null && menu.preparing);
  tabs.finish(menu, null);
  const accounts = [player, alternate];
  assert(_offlineNameError('pLaYeR', accounts) == null);
  assert(_offlineNameError('oThEr', accounts) != null);
  assert(_offlineNameError('A_0', accounts) == null);
  assert(_offlineNameError('0123456789abcdef', accounts) == null);
  for (final invalid in [
    '',
    'ab',
    '0123456789abcdefg',
    'A B',
    'abc ',
    'a-b',
    '玩家1',
  ]) {
    assert(_offlineNameError(invalid, accounts) != null);
  }
  final personal = newTabs().open(row('local'), alternate, false)!;
  assert(personal.account == alternate && personal.mode == _LaunchMode.online);
  assert(!personal.offline && personal.modeLabel == tr('Offline', '离线'));
  final strict = newTabs().open(
    row('local'),
    alternate,
    false,
    mode: _LaunchMode.offline,
  )!;
  assert(strict.offline && strict.modeLabel == personal.modeLabel);
  final reopened = newTabs();
  const games = [
    RunningGame(id: 'a', pid: 41, started: 123, demo: false),
    RunningGame(id: 'b', pid: 42, started: 345, demo: true),
  ];
  reopened.restore([row('a'), row('b')], games);
  final first = reopened.sessions['a']!;
  reopened.restore([row('a')], games);
  assert(
    reopened.sessions.length == 2 &&
        reopened.ownsGame(first, 41) &&
        !first.verify &&
        first.modeLabel == null,
  );
  assert(
    reopened.sessions['b']!.demo &&
        reopened.sessions['b']!.title != first.title &&
        reopened.focused == null,
  );
  assert(
    reopened.open(row('a'), player, false) == null && reopened.focused == first,
  );
  assert(discarded.isEmpty);

  started.clear();
  final clients = [row('one'), row('two'), row('three'), row('four')];
  reopened.enqueue(clients, null, true);
  final one = reopened.sessions['one']!;
  final two = reopened.sessions['two']!;
  final three = reopened.sessions['three']!;
  final four = reopened.sessions['four']!;
  assert(one.preparing && one.demo && one.account == null && !one.verify);
  assert(two.queued && !two.preparing && two.removable && !two.canPause);
  final second = reopened.sessions['b']!;
  assert(listEquals(reopened.topSessions.toList(), [first, second, one]));
  assert(listEquals(reopened.clients.toList(), [one, two, three, four]));
  assert(_clientColumns(4, 720) == 4 && _clientColumns(3, 540) == 3);
  assert(_clientColumns(4, 400) == 2 && _clientColumns(2, 280) == 2);
  assert(_clientColumns(4, 220) == 1);
  assert(reopened.developerLabel == tr('Developer · 4', '开发会话 · 4'));
  assert(two.clientStatus == tr('Queued', '排队中'));
  reopened.close(three);
  reopened.progress(one, event(Stage.starting));
  assert(started.single == 'one' && discarded.single == 'three');
  reopened.progress(one, running(51));
  assert(
    one.running && two.preparing && four.queued && reopened.focused == first,
  );
  reopened.finish(two, 'failed');
  assert(reopened.developerLabel == tr('Dev · 1/3 failed', '开发 · 1/3 失败'));
  assert(one.clientStatus == tr('Running', '运行中'));
  assert(two.clientStatus == tr('Failed', '失败'));
  assert(four.clientStatus == tr('Preparing', '准备中'));
  assert(reopened.select(two) && reopened.topSessions.last == two);
  assert(reopened.select(one) && reopened.ownsGame(one, 51));
  assert(
    reopened.isCurrent(two) && four.preparing && discarded.single == 'three',
  );
  assert(reopened.restart(two) && !reopened.restart(two));
  assert(reopened.developerLabel == tr('Developer · 3', '开发会话 · 3'));
  assert(reopened.page == two && reopened.topSessions.last == two);
  reopened.select(_Page.library);
  assert(reopened.topSessions.last == two);
  reopened.select(reopened.topSessions.last);
  final retry = reopened.sessions['two']!;
  assert(retry.queued && retry.development && identical(retry.row, clients[1]));
  assert(
    retry.account == null &&
        retry.mirror &&
        retry.demo &&
        !retry.offline &&
        retry.failure == null,
  );
  reopened.finish(one, null);
  assert(retry.queued && four.preparing);
  reopened.progress(four, running(54));
  assert(listEquals(started, ['one', 'two', 'four', 'two']));
  reopened.progress(retry, running(52));
  assert(reopened.page == two && reopened.nextRunning(reverse: false) == four);
  assert(reopened.nextRunning(reverse: true) == second);
  reopened.select(four);
  assert(reopened.nextRunning(reverse: false) == first);
  assert(reopened.nextRunning(reverse: true) == two);
  reopened.select(two);
  reopened.finish(retry, 'crash');
  assert(retry.removable && !retry.running && !discarded.contains('two'));
  reopened.close(retry);
  reopened.close(two);
  assert(listEquals(discarded, ['three', 'one', 'two']));
  assert(reopened.ownsGame(four, 54) && reopened.ownsGame(first, 41));
  assert(reopened.page == four && reopened.topSessions.last == four);
  assert(!reopened.select(two) && !reopened.ownsGame(two, 52));
  reopened.finish(four, null);
  assert(reopened.page == _Page.library && reopened.clients.isEmpty);
  assert(listEquals(reopened.topSessions.toList(), [first, second]));

  final pair = newTabs();
  final normal = pair.open(row('normal'), player, false)!;
  pair.enqueue([row('left'), row('right')], player, false);
  final left = pair.sessions['left']!, right = pair.sessions['right']!;
  assert(left.queued && right.queued);
  for (final member in pair.clients) {
    assert(
      member.account == player &&
          member.offline &&
          !member.demo &&
          !member.verify,
    );
  }
  pair.progress(normal, running(60));
  assert(left.preparing && right.queued);
  left.stopping = _Stop.pause;
  pair.finish(left, null);
  assert(right.preparing && left.paused && !discarded.contains('left'));
  assert(pair.restart(left) && left.queued);
  right.stopping = _Stop.cancel;
  pair.finish(right, null);
  assert(left.preparing && discarded.last == 'right' && normal.running);
  assert(pair.page == normal && pair.topSessions.last == left);
  assert(left.account == player && left.offline);
  pair.finish(left, 'failed');
  assert(
    pair.restart(left) && left.account == player && left.offline && !left.demo,
  );

  discarded.clear();
  final detached = newTabs();
  detached.restore([row('b'), row('unknown')], games, development: true);
  final client = detached.sessions.values.single;
  assert(client.development && detached.ownsGame(client, 42));
  assert(client.demo && !client.offline);
  const replacementGame = RunningGame(
    id: 'b',
    pid: 43,
    started: 678,
    demo: true,
  );
  detached.select(client);
  detached.disconnected(client, [replacementGame]);
  assert(detached.ownsGame(detached.sessions['b']!, 43));
  detached.disconnected(client, [games.last]);
  assert(detached.ownsGame(detached.sessions['b']!, 43));
  assert(
    detached.topSessions.single == detached.page && !detached.select(client),
  );
  detached.disconnected(detached.sessions['b']!, []);
  assert(detached.sessions.isEmpty && discarded.single == 'b');
  detached.restore([row('a')], games, development: true);
  final local = detached.clients.single;
  assert(
    local.offline && !local.demo && !local.verify && local.account == null,
  );
  return true;
}
