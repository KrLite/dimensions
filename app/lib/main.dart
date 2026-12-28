import 'dart:async';
import 'dart:io';
import 'dart:ui' show AppExitResponse;

import 'package:file_selector/file_selector.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge.dart'
    show AnyhowException;
import 'package:prism_ui/icons/icons.dart';
import 'package:prism_ui/prism_ui.dart';

import 'home.dart';
import 'instance.dart';
import 'local_server.dart';
import 'mods.dart';
import 'pack.dart' as modpack;
import 'src/rust/api.dart';
import 'src/rust/frb_generated.dart';
import 'strings.dart';

part 'create.dart';
part 'developer.dart';
part 'projects.dart';
part 'compare.dart';
part 'library.dart';
part 'packs.dart';
part 'worlds.dart';
part 'logs.dart';
part 'gallery.dart';
part 'preferences.dart';
part 'transfers.dart';

final _preferences = ValueNotifier<AppSettings?>(null);

const _preview = kDebugMode && bool.fromEnvironment('DIMENSIONS_PREVIEW');
String _message(Object e) => e is AnyhowException ? e.message : e.toString();

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  assert(_testSessionTabs());
  await RustLib.init();
  runApp(
    ValueListenableBuilder<AppSettings?>(
      valueListenable: _preferences,
      builder: (context, config, _) {
        final language = config?.language ?? 'system';
        languageOverride = language == 'system' ? null : Locale(language);
        return PrismApp(
          locale: languageOverride,
          theme: ThemeData(brightness: Brightness.light),
          darkTheme: ThemeData(brightness: Brightness.dark),
          themeMode: ThemeMode.values.byName(config?.appearance ?? 'system'),
          title: _preview
              ? tr('Dimensions Preview', 'Dimensions 预览版')
              : 'Dimensions',
          debugShowCheckedModeBanner: false,
          supportedLocales: const [Locale('en'), Locale('zh')],
          localizationsDelegates: const [
            PrismStrings(),
            GlobalWidgetsLocalizations.delegate,
          ],
          builder: (context, child) => ViewScope(
            size: MediaQuery.sizeOf(context),
            isMobile: false,
            child: child!,
          ),
          home: Workspace(),
        );
      },
    ),
  );
}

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
        (mode != _LaunchMode.verify || existing.failure == null)) {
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

const _clientGap = 8.0;

int _clientColumns(int count, double width) {
  final columns = count.clamp(1, 4);
  if (width >= columns * 168 + (columns - 1) * _clientGap) return columns;
  return width >= 248 ? 2 : 1;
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
  assert(tabs.open(row('b'), alternate, false) == null);
  assert(tabs.restart(offline) && offline.account == player && offline.offline);
  assert(offline.mirror && offline.preparing);
  tabs.finish(offline, null);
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

final _playerName = RegExp(r'^[A-Za-z0-9_]{3,16}$');

String? _offlineNameError(String name, List<Profile> profiles) {
  if (!_playerName.hasMatch(name)) {
    return tr(
      'Use 3–16 letters (A–Z), digits or underscores.',
      '请输入 3–16 个英文字母、数字或下划线。',
    );
  }
  final key = name.toLowerCase();
  if (profiles.any((p) => p.local && p.name.toLowerCase() == key)) {
    return tr('This offline player already exists.', '该离线玩家已存在。');
  }
  return null;
}

class Workspace extends StatefulWidget {
  const Workspace({super.key});
  @override
  State<Workspace> createState() => _WorkspaceState();
}

class _WorkspaceState extends State<Workspace> {
  List<Instance> rows = [];
  List<Profile> profiles = [];
  late final tabs = _SessionTabs(start: run, discard: discard);
  final completed = <String>[];
  final modRevision = <String, int>{};
  final libraryKey = GlobalKey<_LibraryState>();
  final projectsKey = GlobalKey<_ProjectsState>();
  bool comparing = false;
  void repaired(String id) =>
      setState(() => modRevision[id] = (modRevision[id] ?? 0) + 1);
  final tabScroll = ScrollController();
  String? selected, error, note;
  bool loading = true, mirror = false, signingIn = false;
  bool creatingDevelopment = false;
  late final AppLifecycleListener lifecycle;
  Timer? gameWatch;

  @override
  void initState() {
    super.initState();
    lifecycle = AppLifecycleListener(
      onExitRequested: () async {
        final running = tabs.sessions.values.any((s) => s.running);
        final busy = tabs.preparing || creatingDevelopment || signingIn;
        final gradle = projectsKey.currentState;
        final building = gradle?.busy == true;
        if (!running && !busy && !building) return AppExitResponse.exit;
        final leave = await showFloatingDialog<bool>(
          context: context,
          child: AlertDialog(
            title: tr('Quit Dimensions?', '退出 Dimensions？'),
            actions: [
              TextButton(
                onPressed: () => Navigator.pop(context, true),
                child: Text(tr('Quit', '退出')),
              ),
              TextButton(
                onPressed: () => Navigator.pop(context, false),
                child: Text(tr('Cancel', '取消')),
              ),
            ],
            child: Text(
              [
                if (busy)
                  tr('This interrupts the current operation.', '当前操作将中断。'),
                if (building)
                  tr('The Gradle task will stop.', '当前 Gradle 任务将停止。'),
                if (running)
                  tr('Minecraft will keep running.', 'Minecraft 将继续运行。'),
              ].join('\n'),
            ),
          ),
        );
        if (leave == true && building) {
          try {
            await gradle!.stop().timeout(const Duration(seconds: 10));
          } catch (e) {
            if (mounted) setState(() => error = _message(e));
            return AppExitResponse.cancel;
          }
        }
        return leave == true ? AppExitResponse.exit : AppExitResponse.cancel;
      },
    );
    load();
  }

  @override
  void dispose() {
    gameWatch?.cancel();
    lifecycle.dispose();
    tabScroll.dispose();
    super.dispose();
  }

  Future<void> guard(Future<void> Function() operation) async {
    setState(() {
      error = null;
      note = null;
    });
    try {
      await operation();
    } catch (e) {
      if (mounted) setState(() => error = _message(e));
    }
  }

  Future<void> load() => guard(() async {
    _preferences.value = await settingsGet(preview: _preview);
    final games = await runningGames(preview: _preview);
    final instances = await listInstances(preview: _preview);
    final clients =
        games.any((game) => !instances.any((row) => row.id == game.id))
        ? await developmentInstances(preview: _preview)
        : const <Instance>[];
    final users = await accountsList(preview: _preview);
    final source = await mirrorEnabled(preview: _preview);
    if (mounted) {
      setState(() {
        rows = instances;
        profiles = users;
        mirror = source;
        tabs.restore(rows, games);
        tabs.restore(clients, games, development: true);
        loading = false;
      });
      scheduleWatch();
    }
  });

  void scheduleWatch() {
    if (!mounted || !tabs.sessions.values.any((s) => s.recovered != null)) {
      return;
    }
    gameWatch = Timer(const Duration(seconds: 2), () async {
      try {
        final games = await runningGames(preview: _preview);
        if (!mounted) return;
        final detached = tabs.sessions.values
            .where((s) => s.recovered != null && !games.contains(s.recovered))
            .toList();
        final ended = <_Session>[];
        for (final client in detached) {
          if (client.development &&
              !games.any((game) => game.id == client.row.id) &&
              await awaitingGameExit(preview: _preview, id: client.row.id)) {
            continue;
          }
          if (tabs.isCurrent(client)) ended.add(client);
        }
        if (!mounted || ended.isEmpty) return;
        setState(() {
          for (final s in ended) {
            tabs.disconnected(s, games);
          }
          tabs.restore(rows, games);
        });
        revealTab();
        await refresh();
      } catch (e) {
        if (mounted) setState(() => error = _message(e));
      } finally {
        scheduleWatch();
      }
    });
  }

  Future<void> refresh([String? id]) async {
    final instances = await listInstances(preview: _preview);
    if (mounted) {
      setState(() {
        rows = instances;
        selected = id ?? selected;
      });
    }
  }

  void go(_Destination next, {bool showClient = false}) {
    if (!mounted || !tabs.select(next)) return;
    setState(() => error = note = null);
    revealTab();
    if (next case _Session(gamePid: final pid?)
        when !next.development || showClient) {
      windowAction(next, pid);
    }
  }

  void cycleGame({required bool reverse}) {
    final next = tabs.nextRunning(reverse: reverse);
    if (next != null) go(next, showClient: true);
  }

  void revealTab() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || !tabScroll.hasClients) return;
      final position = tabScroll.position;
      if (position.maxScrollExtent == 0) return;
      var index = tabs.launcher.index;
      var count = _Page.values.length;
      for (final session in tabs.topSessions) {
        if (session == tabs.focused) index = count;
        count++;
      }
      final width =
          (position.viewportDimension + position.maxScrollExtent) / count;
      final left = index * width;
      final right = left + width - position.viewportDimension;
      if (left < position.pixels) {
        tabScroll.jumpTo(left);
      } else if (right > position.pixels) {
        tabScroll.jumpTo(right);
      }
    });
  }

  void select(Instance row, _Page next) {
    selected = row.id;
    go(next);
  }

  void add({bool pack = false}) => guard(() async {
    final created = pack
        ? await modpack.importPack(context, _preview)
        : await showFloatingDialog<Instance>(
            context: context,
            dismissible: false,
            child: const _NewInstance(),
          );
    if (created != null && mounted) {
      await refresh(created.id);
      if (mounted) go(_Page.home);
    }
  });
  Profile? get user => profiles.where((p) => p.selected).firstOrNull;
  Future<void> login() => guard(() async {
    if (signingIn) return;
    setState(() => signingIn = true);
    try {
      profiles = await signIn(preview: _preview);
    } finally {
      if (mounted) setState(() => signingIn = false);
    }
  });

  Future<void> develop(Instance row) => guard(() async {
    if (creatingDevelopment) return;
    setState(() => creatingDevelopment = true);
    try {
      final account = user;
      final options = await _showDeveloper(context, row, account);
      if (options == null || !mounted) return;
      final clients = await createDevelopment(
        id: row.id,
        preview: _preview,
        count: options.count,
        memory: options.memory,
        server: options.server,
      );
      if (!mounted) return;
      tabs.enqueue(clients, account, mirror);
      if (tabs.page == _Page.library) go(tabs.sessions[clients.first.id]!);
    } finally {
      if (mounted) setState(() => creatingDevelopment = false);
    }
  });

  Future<void> discard(String id) async {
    modRevision.remove(id);
    try {
      await discardDevelopment(id: id, preview: _preview);
    } catch (e) {
      if (mounted) setState(() => error = _message(e));
    }
  }

  void play(
    Instance row, {
    _LaunchMode mode = _LaunchMode.online,
    String? server,
  }) {
    final existing = tabs.sessions[row.id];
    if (existing != null && existing.running) {
      go(existing);
      return;
    }
    tabs.open(row, user, mirror, mode: mode, server: server);
    setState(() => error = note = null);
    revealTab();
  }

  Future<void> run(_Session session) async {
    final row = session.row;
    String? failure;
    try {
      await for (final event in launch(
        id: row.id,
        preview: _preview,
        account: session.account?.id,
        demo: session.demo,
        offline: session.offline,
        mirror: session.mirror,
        server: session.server,
      )) {
        if (!mounted || !tabs.isCurrent(session)) return;
        setState(() => tabs.progress(session, event));
      }
    } catch (e) {
      failure = _message(e);
    }
    // The stream may close before Rust's cancellation acknowledgement arrives.
    if (session.stopRequest case final request?) await request;
    if (!mounted || !tabs.isCurrent(session)) return;
    setState(() {
      if (session.verify && failure == null && session.stopping == null) {
        note = tr('${row.name} verified', '${row.name} 已验证');
        completed.insert(0, row.name);
        if (completed.length > 20) completed.removeLast();
      }
      tabs.finish(session, failure);
    });
    if (session.paused || session.failure != null) return;
    revealTab();
    if (session.development) return;
    try {
      await refresh();
    } catch (e) {
      if (mounted) setState(() => error = _message(e));
    }
  }

  void stop(_Session session, _Stop action) {
    if (!tabs.isCurrent(session) || session.stopping != null) return;
    if (action == _Stop.pause ? !session.canPause : !session.canCancel) return;
    setState(() => session.stopping = action);
    session.stopRequest = guard(() async {
      var accepted = false;
      try {
        accepted = await cancelLaunch(id: session.row.id);
      } finally {
        if (!accepted && mounted) setState(() => session.stopping = null);
      }
    });
  }

  void restart(_Session session) {
    if (session.account != null && session.account!.id != user?.id) {
      setState(
        () => error = session.paused
            ? tr(
                'Switch back to the original account to resume.',
                '请切换回原账户再继续。',
              )
            : tr(
                'Switch back to the original account to retry.',
                '请切换回原账户再重试。',
              ),
      );
      return;
    }
    if (!tabs.restart(session)) return;
    setState(() => error = note = null);
    revealTab();
  }

  void close(_Session session) {
    if (!session.removable) return;
    setState(() => tabs.close(session));
    revealTab();
  }

  Widget clientOverview(List<_Session> clients, _Session current) {
    final colors = context.colorScheme;
    Widget button(int index, double width) {
      final client = clients[index];
      final selected = client == current;
      final failed = client.failure != null;
      final (fill, foreground) = failed
          ? (colors.errorContainer, colors.onErrorContainer)
          : selected
          ? (colors.primaryContainer, colors.onPrimaryContainer)
          : (colors.surfaceContainerHigh, colors.onSurface);
      final target = client.row.server ?? tr('Main menu', '主菜单');
      final status = '${client.clientStatus} · $target';
      return SizedBox(
        key: ObjectKey(client),
        width: width,
        child: PressSurface(
          shape: AppShape.md,
          look: PressLook.tint,
          selected: selected,
          fill: fill,
          padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
          onPressed: () {
            if (!selected) go(client);
          },
          onKeyEvent: (node, event) {
            final keyboard = HardwareKeyboard.instance;
            final target = switch (event.logicalKey) {
              LogicalKeyboardKey.arrowLeft when index > 0 => index - 1,
              LogicalKeyboardKey.arrowRight when index + 1 < clients.length =>
                index + 1,
              _ => null,
            };
            if (target == null ||
                !SingleActivator(event.logicalKey).accepts(event, keyboard)) {
              return KeyEventResult.ignored;
            }
            if (target < index) {
              node.previousFocus();
            } else {
              node.nextFocus();
            }
            go(clients[target]);
            return KeyEventResult.handled;
          },
          child: Semantics(
            liveRegion: selected || failed,
            label:
                '${client.title}, ${client.modeLabel}, $target, ${client.stageText}',
            excludeSemantics: true,
            child: Tooltip(
              message:
                  '${client.title} · ${client.modeLabel} · $status\n${_description(client.row)}',
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Text(
                    client.title,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: AppTextStyle.subheadline
                        .of(context, emphasized: true)
                        .copyWith(color: foreground),
                  ),
                  Row(
                    spacing: 4,
                    children: [
                      Expanded(
                        child: Text(
                          status,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: context.listCaptionStyle.copyWith(
                            color: selected || failed
                                ? foreground
                                : colors.onSurfaceVariant,
                          ),
                        ),
                      ),
                      if (selected)
                        GlyphIcon(Glyphs.check, size: 14, color: foreground),
                    ],
                  ),
                ],
              ),
            ),
          ),
        ),
      );
    }

    return FocusTraversalGroup(
      child: LayoutBuilder(
        builder: (context, constraints) {
          final columns = _clientColumns(clients.length, constraints.maxWidth);
          final width =
              (constraints.maxWidth - (columns - 1) * _clientGap) / columns;
          final overview = Wrap(
            spacing: _clientGap,
            runSpacing: _clientGap,
            children: [
              for (var i = 0; i < clients.length; i++) button(i, width),
            ],
          );
          if (clients.length <= 4) return overview;
          return ConstrainedBox(
            constraints: const BoxConstraints(maxHeight: 160),
            child: SingleChildScrollView(child: overview),
          );
        },
      ),
    );
  }

  Widget sessionView(_Session session) {
    final row =
        rows.where((r) => r.id == session.row.id).firstOrNull ?? session.row;
    final event = session.progress;
    final stopping = session.stopping != null;
    final busy = tabs.preparing;
    final clients = session.development
        ? tabs.clients.toList(growable: false)
        : const <_Session>[];
    return Padding(
      padding: const EdgeInsets.all(24),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: 14,
        children: [
          if (clients.length > 1)
            clientOverview(clients, session)
          else
            ClipRRect(
              borderRadius: BorderRadius.circular(12),
              child: Stack(
                alignment: Alignment.bottomLeft,
                children: [
                  Positioned.fill(child: InstanceArt(row: row)),
                  Positioned.fill(
                    child: DecoratedBox(
                      decoration: BoxDecoration(
                        gradient: LinearGradient(
                          begin: Alignment.topCenter,
                          end: Alignment.bottomCenter,
                          colors: [Color(0x10061120), Color(0xdd061120)],
                        ),
                      ),
                    ),
                  ),
                  Padding(
                    padding: EdgeInsets.fromLTRB(
                      20,
                      session.failure == null ? 36 : 12,
                      20,
                      14,
                    ),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      spacing: 4,
                      children: [
                        sessionTitle(session),
                        Semantics(
                          liveRegion: true,
                          child: Text(
                            [
                              ?session.modeLabel,
                              ?session.server,
                              if (session.development)
                                session.row.server ?? tr('Main menu', '主菜单')
                              else
                                ?session.account?.name,
                              _description(row),
                              session.stageText,
                            ].join(' · '),
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: const TextStyle(color: Color(0xffeeeeff)),
                          ),
                        ),
                      ],
                    ),
                  ),
                ],
              ),
            ),
          if (clients.length > 1 && comparing)
            Expanded(
              child: _CompareLogs(
                clients: clients,
                onClose: () => setState(() => comparing = false),
              ),
            )
          else ...[
            if (clients.length > 1)
              Align(
                alignment: Alignment.centerRight,
                child: TextButton(
                  onPressed: () => setState(() => comparing = true),
                  child: Text(tr('Compare Logs', '对照日志')),
                ),
              ),
            if (session.preparing || session.paused || session.queued) ...[
              if (session.preparing || (event != null && event.total > 0))
                LinearProgressIndicator(
                  value: event == null || event.total == 0
                      ? null
                      : event.verified / event.total,
                ),
              if (event != null && event.total > 0)
                Text(_transferSummary(session)),
              if (session.canCancel || session.removable)
                Wrap(
                  alignment: WrapAlignment.center,
                  spacing: 8,
                  children: [
                    if (session.paused)
                      restartButton(session, filled: true)
                    else if (session.canPause)
                      TextButton(
                        key: ValueKey((_Stop.pause, stopping)),
                        onPressed: stopping
                            ? null
                            : () => stop(session, _Stop.pause),
                        child: Text(tr('Pause', '暂停')),
                      ),
                    TextButton(
                      key: ValueKey((_Stop.cancel, stopping)),
                      onPressed: stopping
                          ? null
                          : session.removable
                          ? () => close(session)
                          : () => stop(session, _Stop.cancel),
                      child: Text(tr('Cancel', '取消')),
                    ),
                  ],
                ),
            ],
            if (session.failure case final failure?) ...[
              Text(failure, maxLines: 5, overflow: TextOverflow.ellipsis),
              Wrap(
                spacing: 8,
                children: [
                  restartButton(session, filled: true),
                  TextButton(
                    onPressed: () => close(session),
                    child: Text(tr('Close', '关闭')),
                  ),
                ],
              ),
            ],
            if (session.running) gameControls(session),
            if (session.progress?.stage == Stage.running)
              Expanded(
                child: _Logs(
                  key: ValueKey((session, session.failure)),
                  row: row,
                  locked: busy || session.running,
                  live: session.running,
                  onRepaired: repaired,
                ),
              ),
          ],
        ],
      ),
    );
  }

  void addOfflinePlayer() => guard(() async {
    var name = '';
    final result = await showFloatingDialog<String>(
      context: context,
      child: StatefulBuilder(
        builder: (context, update) {
          final problem = _offlineNameError(name, profiles);
          return AlertDialog(
            title: tr('Add offline account', '添加离线账户'),
            hasFields: true,
            actions: [
              TextButton(
                onPressed: () => Navigator.pop(context),
                child: Text(tr('Cancel', '取消')),
              ),
              FilledButton(
                key: ValueKey(problem == null),
                onPressed: problem == null
                    ? () => Navigator.pop(context, name)
                    : null,
                child: Text(tr('Add', '添加')),
              ),
            ],
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              spacing: 8,
              children: [
                Semantics(
                  label: tr('Player name', '玩家名'),
                  child: TextFormField(
                    autofocus: true,
                    onEditingComplete: () {
                      if (_offlineNameError(name, profiles) == null) {
                        Navigator.pop(context, name);
                      }
                    },
                    onChanged: (value) => update(() => name = value),
                  ),
                ),
                if (problem != null) Text(problem),
              ],
            ),
          );
        },
      ),
    );
    if (result == null || !mounted) return;
    final next = await createOfflineAccount(preview: _preview, name: result);
    if (mounted) setState(() => profiles = next);
  });

  Widget settings() {
    final working = tabs.preparing;
    return Center(
      child: SingleChildScrollView(
        padding: const EdgeInsets.all(24),
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 560),
          child: Column(
            spacing: 12,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Text(
                tr('Accounts', '账户'),
                style: const TextStyle(
                  fontSize: 22,
                  fontWeight: FontWeight.w600,
                ),
              ),
              for (final p in profiles)
                Card(
                  inert: true,
                  child: ListRow(
                    title: Text(p.name),
                    subtitle: Text(
                      '${p.selected ? tr('Active · ', '当前账户 · ') : ''}${p.local ? tr('Offline', '离线') : 'Microsoft'}',
                    ),
                    trailing: Row(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        if (!p.selected)
                          TextButton(
                            key: ValueKey(('select', working || signingIn)),
                            onPressed: working || signingIn
                                ? null
                                : () => choose(p, false),
                            child: Text(tr('Use', '使用')),
                          ),
                        TextButton(
                          key: ValueKey(('remove', working || signingIn)),
                          onPressed: working || signingIn
                              ? null
                              : () => choose(p, true),
                          child: Text(
                            p.local
                                ? tr('Remove', '移除')
                                : tr('Sign out', '退出登录'),
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
              if (signingIn)
                ListRow(
                  leading: const ActivityIndicator(size: 20),
                  title: Text(tr('Continue in your browser', '请在浏览器中继续')),
                  trailing: TextButton(
                    onPressed: cancelLogin,
                    child: Text(tr('Cancel', '取消')),
                  ),
                )
              else
                Wrap(
                  spacing: 8,
                  children: [
                    FilledButton(
                      key: ValueKey(('login', working)),
                      onPressed: working ? null : login,
                      child: Text(
                        tr('Sign in with Microsoft', '使用 Microsoft 账户登录'),
                      ),
                    ),
                    TextButton(
                      key: ValueKey(('offline', working)),
                      onPressed: working ? null : addOfflinePlayer,
                      child: Text(tr('Add offline account', '添加离线账户')),
                    ),
                  ],
                ),
              if (_preferences.value case final config?)
                _PreferencesPanel(
                  config: config,
                  guard: guard,
                  locked: tabs.sessions.isNotEmpty,
                ),
              const SizedBox(height: 8),
              Text(
                tr('Game downloads', '游戏下载'),
                style: const TextStyle(
                  fontSize: 18,
                  fontWeight: FontWeight.w600,
                ),
              ),
              SegmentedControl<bool>(
                segments: const [(false, 'Mojang'), (true, 'BMCLAPI → Mojang')],
                value: mirror,
                onChanged: (value) => guard(() async {
                  await setMirror(preview: _preview, enabled: value);
                  if (mounted) setState(() => mirror = value);
                }),
              ),
            ],
          ),
        ),
      ),
    );
  }

  void choose(Profile p, bool remove) => guard(() async {
    final next = await chooseProfile(
      preview: _preview,
      id: p.id,
      remove: remove,
    );
    if (mounted) setState(() => profiles = next);
  });

  @override
  Widget build(BuildContext context) {
    final active = rows.where((r) => !r.archived).toList();
    final recent = active.where((r) => r.lastPlayed > 0 || r.pinned).toList()
      ..sort(
        (a, b) => a.pinned == b.pinned
            ? b.lastPlayed.compareTo(a.lastPlayed)
            : a.pinned
            ? -1
            : 1,
      );
    final current =
        active.where((r) => r.id == selected).firstOrNull ??
        recent.firstOrNull ??
        active.firstOrNull;
    final page = tabs.page;
    final segments = <(_Destination, String)>[
      (_Page.home, tr('Home', '主页')),
      (_Page.library, tr('Library', '实例库')),
      (_Page.projects, tr('Projects', '项目')),
      (_Page.downloads, tr('Downloads', '下载')),
      (_Page.settings, tr('Settings', '设置')),
      for (final s in tabs.topSessions)
        (
          s,
          s.development ? tabs.developerLabel : '${s.indicator} · ${s.title}',
        ),
    ];
    final session = tabs.sessions[current?.id];
    final preparing = tabs.preparing || creatingDevelopment;
    final immersive = page == _Page.home && current != null;
    final content = Stack(
      fit: StackFit.expand,
      children: [
        if (page == _Page.home)
          if (loading)
            Center(
              child: error == null
                  ? const ActivityIndicator.page()
                  : TextButton(onPressed: load, child: Text(tr('Retry', '重试'))),
            )
          else if (current == null)
            Center(
              child: Wrap(
                spacing: 12,
                children: [
                  FilledButton(
                    onPressed: () => add(),
                    child: Text(tr('New Instance', '新建实例')),
                  ),
                  TextButton(
                    onPressed: () => add(pack: true),
                    child: Text(tr('Import Modpack…', '导入整合包…')),
                  ),
                ],
              ),
            )
          else
            Home(
              current: current,
              recent: recent,
              coverPath: current.coverPath,
              onEdit: () {
                libraryKey.currentState?.showDetail();
                select(current, _Page.library);
              },
              onSelect: (r) => select(r, _Page.home),
              playLabel:
                  session?.stageText ??
                  (user == null ? tr('Sign in', '登录') : tr('Play', '启动')),
              onPlay: preparing && session == null ? null : () => play(current),
            ),
        Positioned.fill(
          key: const ValueKey('library'),
          top: 64,
          child: ExcludeFocus(
            excluding: page != _Page.library,
            child: Offstage(
              offstage: page != _Page.library,
              child: _Library(
                key: libraryKey,
                rows: rows,
                signedIn: user != null,
                current: current,
                modRevision: modRevision[current?.id] ?? 0,
                visible: page == _Page.library,
                onRepaired: repaired,
                locked:
                    preparing ||
                    session?.running == true ||
                    session?.paused == true,
                onSelect: (r) => select(r, _Page.library),
                onHome: (r) => select(r, _Page.home),
                onChange: refresh,
                onPlay: play,
                onDevelop: develop,
                onAdd: add,
                guard: guard,
              ),
            ),
          ),
        ),
        Positioned.fill(
          top: 64,
          child: ExcludeFocus(
            excluding: page != _Page.projects,
            child: Offstage(
              offstage: page != _Page.projects,
              child: _Projects(key: projectsKey),
            ),
          ),
        ),
        if (page == _Page.settings) Positioned.fill(top: 64, child: settings()),
        if (page == _Page.downloads)
          Positioned.fill(top: 64, child: downloads()),
        if (page is _Session)
          Positioned.fill(top: 64, child: sessionView(page)),
        if (Platform.isMacOS)
          Positioned(
            top: 0,
            left: 0,
            right: 0,
            height: 64,
            child: Listener(
              behavior: HitTestBehavior.opaque,
              onPointerDown: (event) {
                if (event.buttons == 1) {
                  const channel = MethodChannel(
                    'dev.krlite.dimensions/titlebar',
                  );
                  unawaited(channel.invokeMethod<void>('drag'));
                }
              },
            ),
          ),
        Positioned(
          top: 10,
          // Keep the native traffic lights and a drag region clear even with many tabs.
          left: Platform.isMacOS ? 92 : 12,
          right: Platform.isMacOS ? 92 : 12,
          child: Center(
            child: ClipRRect(
              borderRadius: BorderRadius.circular(24),
              child: Surface(
                color: context.colorScheme.surface.withValues(
                  alpha: immersive ? .94 : 1,
                ),
                child: SingleChildScrollView(
                  controller: tabScroll,
                  scrollDirection: Axis.horizontal,
                  child: SizedBox(
                    width: tabs.sessions.isEmpty
                        ? 520
                        : 136.0 * segments.length,
                    child: SegmentedControl<_Destination>(
                      value: page,
                      onChanged: go,
                      segments: segments,
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
        if (error != null || note != null)
          Positioned(
            bottom: 10,
            left: 16,
            right: 16,
            child: Card(
              inert: true,
              isError: error != null,
              child: ListRow(
                title: Text(
                  error ?? note!,
                  maxLines: 3,
                  overflow: TextOverflow.ellipsis,
                ),
                trailing: TextButton(
                  onPressed: () => setState(() {
                    error = note = null;
                  }),
                  child: Text(tr('Close', '关闭')),
                ),
              ),
            ),
          ),
      ],
    );
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.keyN, meta: true): () => add(),
        const SingleActivator(LogicalKeyboardKey.keyN, control: true): () =>
            add(),
        const SingleActivator(LogicalKeyboardKey.comma, meta: true): () =>
            go(_Page.settings),
        if (tabs.sessions.values.any((s) => s.gamePid != null)) ...{
          const SingleActivator(
            LogicalKeyboardKey.tab,
            control: true,
            includeRepeats: false,
          ): () =>
              cycleGame(reverse: false),
          const SingleActivator(
            LogicalKeyboardKey.tab,
            control: true,
            shift: true,
            includeRepeats: false,
          ): () =>
              cycleGame(reverse: true),
        },
      },
      child: Focus(
        autofocus: true,
        child: Surface(color: context.colorScheme.surface, child: content),
      ),
    );
  }
}
