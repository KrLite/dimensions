import 'dart:async';
import 'dart:io';
import 'dart:ui' show AppExitResponse, ImageFilter;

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
part 'sessions.dart';
part 'title_bar.dart';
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
          theme: _theme(Brightness.light),
          darkTheme: _theme(Brightness.dark),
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

const _clientGap = 8.0;

int _clientColumns(int count, double width) {
  final columns = count.clamp(1, 4);
  if (width >= columns * 168 + (columns - 1) * _clientGap) return columns;
  return width >= 248 ? 2 : 1;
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
  _Tool? drawer;

  void showTool(_Tool? tool) => setState(() => drawer = tool);
  final completed = <String>[];
  final modRevision = <String, int>{};
  final libraryKey = GlobalKey<_LibraryState>();
  final projectsKey = GlobalKey<_ProjectsState>();
  bool comparing = false;
  void repaired(String id) =>
      setState(() => modRevision[id] = (modRevision[id] ?? 0) + 1);
  String? selected, error, note;
  bool loading = true, mirror = false, signingIn = false;
  bool creatingDevelopment = false;
  late final AppLifecycleListener lifecycle;
  Timer? gameWatch;
  static const _titlebar = MethodChannel('dev.krlite.dimensions/titlebar');

  @override
  void initState() {
    super.initState();
    if (Platform.isMacOS) {
      _titlebar.setMethodCallHandler((call) async {
        if (ModalRoute.of(context)?.isCurrent != true) return;
        switch (call.method) {
          case 'settings':
            showTool(_Tool.settings);
          case 'newInstance':
            if (drawer == null) add();
          default:
            throw MissingPluginException();
        }
      });
    }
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
    if (Platform.isMacOS) _titlebar.setMethodCallHandler(null);
    gameWatch?.cancel();
    lifecycle.dispose();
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
    setState(() {
      drawer = null;
      error = note = null;
    });
    if (next case _Session(gamePid: final pid?)
        when !next.development || showClient) {
      windowAction(next, pid);
    }
  }

  void cycleGame({required bool reverse}) {
    final next = tabs.nextRunning(reverse: reverse);
    if (next != null) go(next, showClient: true);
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
      if (tabs.clients.isEmpty) comparing = false;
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
    tabs.open(
      row,
      user,
      mirror,
      mode: mode,
      server: server,
      onMissingAccount: () => drawer = _Tool.settings,
    );
    setState(() => error = note = null);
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
    setState(() {
      drawer = null;
      error = note = null;
    });
  }

  void close(_Session session) {
    if (!session.removable) return;
    setState(() => tabs.close(session));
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
    final session = tabs.sessions[current?.id];
    final preparing = tabs.preparing || creatingDevelopment;
    final content = Stack(
      fit: StackFit.expand,
      children: [
        ExcludeFocus(
          excluding: drawer != null,
          // Keep moving overlays outside the glass capture and pause the scene
          // under a modal drawer. A visible inactive window still animates.
          child: TickerMode(
            enabled: drawer == null,
            child: RepaintBoundary(
              child: LiquidGlassScope(
                enabled: true,
                quality: LiquidGlassQuality.standard,
                child: LiquidGlassHost(
                  enabled: true,
                  child: Stack(
                    fit: StackFit.expand,
                    children: [
                      _WorkspacePage(
                        active: page == _Page.home,
                        child: loading
                            ? Center(
                                child: error == null
                                    ? const ActivityIndicator.page()
                                    : TextButton(
                                        onPressed: load,
                                        child: Text(tr('Retry', '重试')),
                                      ),
                              )
                            : current == null
                            ? Center(
                                child: Wrap(
                                  spacing: 12,
                                  children: [
                                    FilledButton(
                                      onPressed: () => add(),
                                      child: Text(tr('New Instance', '新建实例')),
                                    ),
                                    TextButton(
                                      onPressed: () => add(pack: true),
                                      child: Text(
                                        tr('Import Modpack…', '导入整合包…'),
                                      ),
                                    ),
                                  ],
                                ),
                              )
                            : Home(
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
                                    (user == null
                                        ? tr('Sign in', '登录')
                                        : tr('Play', '启动')),
                                onPlay: preparing && session == null
                                    ? null
                                    : () => play(current),
                              ),
                      ),
                      Positioned.fill(
                        key: const ValueKey('library'),
                        top: 64,
                        child: _WorkspacePage(
                          active: page == _Page.library,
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
                      Positioned.fill(
                        top: 64,
                        child: _WorkspacePage(
                          active: page == _Page.projects,
                          child: _Projects(key: projectsKey),
                        ),
                      ),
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
                                unawaited(_titlebar.invokeMethod<void>('drag'));
                              }
                            },
                          ),
                        ),
                      Positioned(
                        // Center the 38 pt controls in AppKit's 52 pt unified toolbar.
                        top: Platform.isMacOS ? 7 : 12,
                        left: 0,
                        right: 0,
                        child: _TitleBar(
                          tabs: tabs,
                          go: go,
                          showTool: showTool,
                          overArtwork: page == _Page.home && current != null,
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            ),
          ),
        ),
        _ToolDrawer(
          tool: drawer,
          close: () => showTool(null),
          child: switch (drawer) {
            _Tool.settings => settings(),
            _Tool.downloads => downloads(),
            null => null,
          },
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
        if (drawer == null) ...{
          const SingleActivator(LogicalKeyboardKey.keyN, meta: true): () =>
              add(),
          const SingleActivator(LogicalKeyboardKey.keyN, control: true): () =>
              add(),
        } else
          const SingleActivator(LogicalKeyboardKey.escape): () =>
              showTool(null),
        const SingleActivator(LogicalKeyboardKey.comma, meta: true): () =>
            showTool(_Tool.settings),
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
