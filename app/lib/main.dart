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
import 'package:prism_ui/prism_ui.dart';

import 'home.dart';
import 'mods.dart';
import 'pack.dart' as modpack;
import 'src/rust/api.dart';
import 'src/rust/frb_generated.dart';
import 'strings.dart';

part 'create.dart';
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

enum _Page implements _Destination { home, library, downloads, settings }

enum _Stop { pause, cancel }

class _Session implements _Destination {
  _Session(this.row, this.title, this.account, this.mirror, this.demo);
  final bool demo;
  RunningGame? recovered;
  bool get verify => recovered == null && !demo && account == null;

  final Instance row;
  final String title;
  final Profile? account;
  final bool mirror;
  Progress? progress;
  String? failure;
  _Stop? stopping;
  Future<void>? stopRequest;
  bool paused = false;

  bool get running => failure == null && progress?.stage == Stage.running;
  int? get gamePid => running && progress!.pid > 0 ? progress!.pid : null;
  bool get preparing => !running && !paused && failure == null;
  bool get canCancel =>
      preparing && progress != null && progress!.stage != Stage.starting;
  bool get canPause => canCancel && progress!.stage != Stage.authorizing;

  String get stageText {
    if (failure != null) return tr('Failed', '失败');
    if (paused) return tr('Paused', '已暂停');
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

  String get indicator {
    if (!preparing || stopping != null) return stageText;
    final event = progress;
    if (event != null && event.total > 0) {
      return '${event.verified * 100 ~/ event.total}%';
    }
    return switch (event?.stage) {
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
  final sessions = <String, _Session>{};
  _Page launcher = _Page.home;
  _Session? focused;
  _Destination get page => focused ?? launcher;
  bool get preparing => sessions.values.any((s) => s.preparing);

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

  void restore(List<Instance> rows, List<RunningGame> games) {
    for (final row in rows) {
      if (row.archived || sessions.containsKey(row.id)) continue;
      final game = games.where((g) => g.id == row.id).firstOrNull;
      if (game == null) continue;
      sessions[row.id] = _Session(row, titleFor(row), null, false, game.demo)
        ..recovered = game
        ..progress = Progress(
          stage: Stage.running,
          verified: 0,
          total: 0,
          pid: game.pid,
          speed: 0,
          remaining: 0,
        );
    }
  }

  _Session? open(
    Instance row,
    Profile? account,
    bool mirror, {
    bool verify = false,
    bool demo = false,
    bool retry = false,
  }) {
    final existing = sessions[row.id];
    if (existing != null && ((!retry && !verify) || existing.failure == null)) {
      focused = existing;
      return null;
    }
    if (!verify && !demo && account == null) {
      select(_Page.settings);
      return null;
    }
    if (preparing) return null;
    final title = existing?.title ?? titleFor(row);
    final session = _Session(
      row,
      title,
      verify || demo ? null : account,
      mirror,
      demo,
    );
    sessions[row.id] = session;
    focused = session;
    return session;
  }

  bool resume(_Session session) {
    if (!isCurrent(session) || !session.paused || preparing) return false;
    session.paused = false;
    session.progress = null;
    return true;
  }

  void close(_Session session) {
    if (!isCurrent(session)) return;
    sessions.remove(session.row.id);
    if (focused == session) focused = null;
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
  }
}

bool _testSessionTabs() {
  Instance row(String id) => Instance(
    id: id,
    name: 'Test',
    version: '26.4.1',
    fabric: false,
    archived: false,
    pinned: false,
    memoryMb: 2048,
    lastPlayed: 0,
  );
  const player = Profile(id: 'player', name: 'Player', selected: true);
  final tabs = _SessionTabs();
  Progress running(int pid) => Progress(
    stage: Stage.running,
    verified: 0,
    total: 0,
    pid: pid,
    speed: 0,
    remaining: 0,
  );
  final game = tabs.open(row('a'), player, false)!;
  assert(tabs.open(row('b'), player, false) == null);
  assert(tabs.nextRunning(reverse: false) == null);
  game.progress = running(0);
  assert(tabs.nextRunning(reverse: true) == null && !tabs.ownsGame(game, 0));
  game.progress = running(1);
  assert(tabs.nextRunning(reverse: true) == game && tabs.ownsGame(game, 1));
  final install = tabs.open(row('b'), player, true, verify: true)!;
  assert(install.title != game.title);
  assert(tabs.open(row('a'), player, true) == null && tabs.focused == game);
  install.stopping = _Stop.pause;
  tabs.finish(install, null);
  assert(install.paused && !tabs.preparing && tabs.focused == game);
  final other = tabs.open(row('c'), player, false)!;
  assert(!tabs.resume(install));
  other.progress = const Progress(
    stage: Stage.assets,
    verified: 2,
    total: 5,
    pid: 0,
    speed: 0,
    remaining: 3,
  );
  assert(other.canPause && other.indicator == '40%');
  other.stopping = _Stop.pause;
  tabs.finish(other, null);
  assert(tabs.resume(other) && other.account == player && !other.mirror);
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
  assert(tabs.resume(install) && install.account == null && install.mirror);
  assert(!tabs.resume(install));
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
  final repair = tabs.open(row('a'), player, false, verify: true)!;
  assert(repair.account == null && repair.preparing && tabs.focused == repair);
  tabs.finish(repair, null);
  final trial = tabs.open(row('b'), player, false, demo: true)!;
  assert(!trial.verify && trial.demo && trial.account == null);
  final reopened = _SessionTabs();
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
        !first.verify,
  );
  assert(
    reopened.sessions['b']!.demo &&
        reopened.sessions['b']!.title != first.title &&
        reopened.focused == null,
  );
  assert(
    reopened.open(row('a'), player, false) == null && reopened.focused == first,
  );
  return true;
}

class Workspace extends StatefulWidget {
  const Workspace({super.key});
  @override
  State<Workspace> createState() => _WorkspaceState();
}

class _WorkspaceState extends State<Workspace> {
  List<Instance> rows = [];
  List<Profile> profiles = [];
  final tabs = _SessionTabs();
  final completed = <String>[];
  final modRevision = <String, int>{};
  final libraryKey = GlobalKey<_LibraryState>();
  void repaired(String id) =>
      setState(() => modRevision[id] = (modRevision[id] ?? 0) + 1);
  final tabScroll = ScrollController();
  String? selected, error, note;
  bool loading = true, mirror = false, signingIn = false;
  late final AppLifecycleListener lifecycle;
  Timer? gameWatch;

  @override
  void initState() {
    super.initState();
    lifecycle = AppLifecycleListener(
      onExitRequested: () async {
        final running = tabs.sessions.values.any((s) => s.running);
        final busy = tabs.preparing || signingIn;
        if (!running && !busy) return AppExitResponse.exit;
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
                if (running)
                  tr('Minecraft will keep running.', 'Minecraft 将继续运行。'),
              ].join('\n'),
            ),
          ),
        );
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
    final users = await accountsList(preview: _preview);
    final source = await mirrorEnabled(preview: _preview);
    if (mounted) {
      setState(() {
        rows = instances;
        profiles = users;
        mirror = source;
        tabs.restore(rows, games);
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
        final ended = tabs.sessions.values
            .where((s) => s.recovered != null && !games.contains(s.recovered))
            .toList();
        if (ended.isEmpty) return;
        setState(() {
          for (final s in ended) {
            tabs.close(s);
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

  void go(_Destination next) {
    if (!mounted || !tabs.select(next)) return;
    setState(() => error = note = null);
    revealTab();
    if (next case _Session(gamePid: final pid?)) windowAction(next, pid);
  }

  void cycleGame({required bool reverse}) {
    final next = tabs.nextRunning(reverse: reverse);
    if (next != null) go(next);
  }

  void revealTab() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || !tabScroll.hasClients) return;
      final position = tabScroll.position;
      if (position.maxScrollExtent == 0) return;
      final index = tabs.focused == null
          ? tabs.launcher.index
          : _Page.values.length +
                tabs.sessions.values.takeWhile((s) => s != tabs.focused).length;
      final width =
          (position.viewportDimension + position.maxScrollExtent) /
          (_Page.values.length + tabs.sessions.length);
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

  void play(
    Instance row, {
    bool verify = false,
    bool demo = false,
    bool retry = false,
  }) {
    final existing = tabs.sessions[row.id];
    if (existing != null && existing.running) {
      go(existing);
      return;
    }
    if (retry && !verify && !demo && existing?.account?.id != user?.id) {
      setState(
        () => error = tr(
          'Switch back to the original account to retry.',
          '请切换回原账户再重试。',
        ),
      );
      return;
    }
    final session = tabs.open(
      row,
      user,
      retry && existing != null ? existing.mirror : mirror,
      verify: verify,
      demo: demo,
      retry: retry,
    );
    setState(() => error = note = null);
    revealTab();
    if (session != null) run(session);
  }

  void retry(_Session session) {
    if (!tabs.isCurrent(session) || session.failure == null || tabs.preparing) {
      return;
    }
    play(session.row, verify: session.verify, demo: session.demo, retry: true);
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
        mirror: session.mirror,
      )) {
        if (!mounted || !tabs.isCurrent(session)) return;
        setState(() => session.progress = event);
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

  void resume(_Session session) {
    if (!tabs.isCurrent(session) || !session.paused) return;
    if (session.account != null && session.account!.id != user?.id) {
      setState(
        () => error = tr(
          'Switch back to the original account to resume.',
          '请切换回原账户再继续。',
        ),
      );
      return;
    }
    if (!tabs.resume(session)) return;
    setState(() => error = note = null);
    run(session);
  }

  void close(_Session session) {
    if (!session.paused && session.failure == null) return;
    setState(() => tabs.close(session));
    revealTab();
  }

  Widget sessionView(_Session session) {
    final row =
        rows.where((r) => r.id == session.row.id).firstOrNull ?? session.row;
    final event = session.progress;
    final stopping = session.stopping != null;
    final busy = tabs.preparing;
    return Padding(
      padding: const EdgeInsets.all(24),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: 14,
        children: [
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
                      Text(
                        session.title,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: const TextStyle(
                          color: Color(0xffffffff),
                          fontSize: 24,
                          fontWeight: FontWeight.bold,
                        ),
                      ),
                      Semantics(
                        liveRegion: true,
                        child: Text(
                          [
                            if (session.demo) tr('Demo', '试玩'),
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
          if (session.preparing || session.paused) ...[
            if (!session.paused || (event != null && event.total > 0))
              LinearProgressIndicator(
                value: event == null || event.total == 0
                    ? null
                    : event.verified / event.total,
              ),
            if (event != null && event.total > 0)
              Text(_transferSummary(session)),
            if (session.canCancel || session.paused)
              Row(
                mainAxisAlignment: MainAxisAlignment.center,
                spacing: 8,
                children: [
                  if (session.paused)
                    FilledButton(
                      key: ValueKey(busy),
                      onPressed: busy ? null : () => resume(session),
                      child: Text(tr('Resume', '继续')),
                    )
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
                        : session.paused
                        ? () => close(session)
                        : () => stop(session, _Stop.cancel),
                    child: Text(tr('Cancel', '取消')),
                  ),
                ],
              ),
          ],
          if (session.failure case final failure?) ...[
            Text(failure, maxLines: 5, overflow: TextOverflow.ellipsis),
            Row(
              spacing: 8,
              children: [
                FilledButton(
                  key: ValueKey(busy),
                  onPressed: busy ? null : () => retry(session),
                  child: Text(tr('Retry', '重试')),
                ),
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
      ),
    );
  }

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
                      p.selected
                          ? tr('Active · Microsoft', '当前账户 · Microsoft')
                          : 'Microsoft',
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
                          child: Text(tr('Sign out', '退出登录')),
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
                Align(
                  alignment: Alignment.centerLeft,
                  child: FilledButton(
                    key: ValueKey(working),
                    onPressed: working ? null : login,
                    child: Text(
                      tr('Sign in with Microsoft', '使用 Microsoft 账户登录'),
                    ),
                  ),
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
    final session = tabs.sessions[current?.id];
    final preparing = tabs.preparing;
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
          child: Offstage(
            offstage: page != _Page.library,
            child: _Library(
              key: libraryKey,
              rows: rows,
              current: current,
              modRevision: modRevision[current?.id] ?? 0,
              onRepaired: repaired,
              locked:
                  preparing ||
                  session?.running == true ||
                  session?.paused == true,
              onSelect: (r) => select(r, _Page.library),
              onHome: (r) => select(r, _Page.home),
              onChange: refresh,
              onPlay: play,
              onAdd: add,
              guard: guard,
            ),
          ),
        ),
        if (page == _Page.settings) Positioned.fill(top: 64, child: settings()),
        if (page == _Page.downloads)
          Positioned.fill(top: 64, child: downloads()),
        if (page is _Session)
          Positioned.fill(top: 64, child: sessionView(page)),
        Positioned(
          top: 10,
          left: 12,
          right: 12,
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
                        ? 420
                        : 136.0 * (_Page.values.length + tabs.sessions.length),
                    child: SegmentedControl<_Destination>(
                      value: page,
                      onChanged: go,
                      segments: [
                        (_Page.home, tr('Home', '主页')),
                        (_Page.library, tr('Library', '实例库')),
                        (_Page.downloads, tr('Downloads', '下载')),
                        (_Page.settings, tr('Settings', '设置')),
                        for (final s in tabs.sessions.values)
                          (s, '${s.indicator} · ${s.title}'),
                      ],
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
