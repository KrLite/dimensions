import 'dart:async';
import 'dart:io';
import 'dart:ui' show AppExitResponse, ImageFilter;
import 'dart:ui' as ui show Image;

import 'package:file_selector/file_selector.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge.dart'
    show AnyhowException;
import 'package:prism_ui/icons/icons.dart';
import 'package:prism_ui/prism_ui.dart';

import 'download_cards.dart';
import 'download_flight.dart';
import 'download_manager.dart';
import 'pack_catalog.dart';
import 'filtered_list.dart';
import 'group_combo.dart';
import 'home.dart';
import 'identity.dart';
import 'instance.dart';
import 'local_server.dart';
import 'mods.dart';
import 'motion.dart';
import 'pack.dart' as modpack;
import 'pack_results.dart' show downloadGlyph;
import 'pending_writes.dart';
import 'selection.dart';
import 'src/resource_library.dart';
import 'src/rust/api.dart';
import 'src/rust/frb_generated.dart';
import 'strings.dart';
import 'version_filters.dart';

part 'accounts.dart';
part 'skins.dart';
part 'create.dart';
part 'developer.dart';
part 'projects.dart';
part 'compare.dart';
part 'library.dart';
part 'resources.dart';
part 'resource_actions.dart';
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
bool _isBridgeError(Object e) => e is String || e is AnyhowException;
String _message(Object e) => e is AnyhowException ? e.message : e.toString();

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  await RustLib.init();
  void syncLanguage() =>
      applyLanguage(_preferences.value?.language ?? 'system');
  syncLanguage();
  _preferences.addListener(syncLanguage);
  runApp(
    TranslationProvider(
      child: ValueListenableBuilder<AppSettings?>(
        valueListenable: _preferences,
        builder: (context, config, _) {
          final locale = TranslationProvider.of(context).locale;
          return PrismApp(
            locale: locale.flutterLocale,
            theme: _theme(Brightness.light),
            darkTheme: _theme(Brightness.dark),
            themeMode: ThemeMode.values.byName(config?.appearance ?? 'system'),
            title: _preview ? t.app.dimensionsPreview : 'Dimensions',
            debugShowCheckedModeBanner: false,
            supportedLocales: AppLocaleUtils.supportedLocales,
            localizationsDelegates: const [
              PrismStrings(),
              GlobalWidgetsLocalizations.delegate,
            ],
            builder: (context, child) {
              final media = MediaQuery.of(context);
              final motion = media.disableAnimations
                  ? 'off'
                  : config?.motion ?? 'full';
              return MediaQuery(
                data: media.copyWith(disableAnimations: motion != 'full'),
                child: Motion(
                  reduced: motion == 'reduced',
                  child: ViewScope(
                    size: media.size,
                    isMobile: false,
                    child: child!,
                  ),
                ),
              );
            },
            home: Workspace(),
          );
        },
      ),
    ),
  );
}

const _clientGap = 8.0;

int clientColumns(int count, double width) {
  final columns = count.clamp(1, 4);
  if (width >= columns * 168 + (columns - 1) * _clientGap) return columns;
  return width >= 248 ? 2 : 1;
}

final _playerName = RegExp(r'^[A-Za-z0-9_]{3,16}$');

String? offlineNameError(String name, List<Profile> profiles) {
  if (!_playerName.hasMatch(name)) {
    return t.app.invalidPlayerName;
  }
  final key = name.toLowerCase();
  if (profiles.any((p) => p.local && p.name.toLowerCase() == key)) {
    return t.app.duplicateOfflinePlayer;
  }
  return null;
}

class Workspace extends StatefulWidget {
  const Workspace({super.key});
  @override
  State<Workspace> createState() => _WorkspaceState();
}

class _WorkspaceState extends State<Workspace> with WidgetsBindingObserver {
  List<Instance> rows = [];
  List<Profile> profiles = [];
  late final tabs = SessionTabs(start: run, discard: discard);
  _Tool? drawer;

  void showTool(_Tool? tool) {
    RawTooltip.dismissAllToolTips();
    setState(() => drawer = tool);
  }

  final downloadTarget = GlobalKey();
  final catalog = PackCatalog();
  DownloadJob? failedDownload;
  late final transfers = DownloadManager(
    preview: _preview,
    onModInstalled: repaired,
    onInstalled: (instance) async {
      if (!mounted) return;
      try {
        await refresh();
      } on Object catch (e) {
        if (!_isBridgeError(e)) rethrow;
        if (mounted) setState(() => error = _message(e));
      }
    },
    onFailure: (job) {
      if (mounted) setState(() => failedDownload = job);
    },
  );

  void submitDownload(InstallRequest request, Rect source) {
    transfers.enqueue(request);
    flyToDownloads(context, source: source, target: downloadTarget);
  }

  final completed = <String>[];
  final modRevision = <String, int>{};
  final libraryKey = GlobalKey<_LibraryState>();
  final projectsKey = GlobalKey<_ProjectsState>();
  late bool openedGradle = false;
  bool comparing = false;
  void repaired(String id) =>
      setState(() => modRevision[id] = (modRevision[id] ?? 0) + 1);
  String? selected, error, note;
  AsyncSnapshot<void> startup = const AsyncSnapshot.waiting();
  bool mirror = false, signingIn = false;
  bool creatingDevelopment = false;
  late final AppLifecycleListener lifecycle;
  Timer? gameWatch;
  static const _titlebar = MethodChannel('dev.krlite.dimensions/titlebar');

  String? _appliedIcon = Platform.isLinux ? null : 'obsidian';

  @override
  void didChangePlatformBrightness() => _syncAppIcon();

  @override
  void didChangeLocales(List<Locale>? locales) =>
      applyLanguage(_preferences.value?.language ?? 'system');

  void _syncAppIcon() {
    final config = _preferences.value;
    if (config == null) return;
    final icon = _activeAppIcon(
      config,
      WidgetsBinding.instance.platformDispatcher.platformBrightness,
    );
    if (icon == _appliedIcon) return;
    _appliedIcon = icon;
    unawaited(
      _applyAppIcon(icon).catchError((Object e) {
        if (!mounted || _appliedIcon != icon) return;
        _appliedIcon = null;
        setState(() => error = _message(e));
      }),
    );
  }

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _preferences.addListener(_syncAppIcon);
    if (Platform.isMacOS) {
      _titlebar.setMethodCallHandler((call) async {
        if (ModalRoute.of(context)?.isCurrent != true) return;
        switch (call.method) {
          case 'settings':
            showTool(_Tool.settings);
          case 'newInstance':
            if (drawer == null) add();
          case 'findInLibrary':
            if (drawer == null && tabs.page == LauncherPage.library) {
              libraryKey.currentState?.find();
            }
          default:
            throw MissingPluginException();
        }
      });
    }
    lifecycle = AppLifecycleListener(
      onExitRequested: () async {
        if (pendingWrites.busy) {
          await showFloatingDialog<void>(
            context: context,
            child: AlertDialog(
              title: t.app.savingChanges,
              actions: [
                TextButton(
                  onPressed: () => Navigator.pop(context),
                  child: Text(t.app.ok),
                ),
              ],
              child: Text(
                t.app.waitForTheCurrentOperationToFinishBeforeQuitting,
              ),
            ),
          );
          return AppExitResponse.cancel;
        }
        final running = tabs.sessions.values.any((s) => s.running);
        final busy = tabs.preparing || creatingDevelopment || signingIn;
        final gradle = projectsKey.currentState;
        final building = gradle?.busy == true;
        if (!running && !busy && !building) return AppExitResponse.exit;
        final leave = await showFloatingDialog<bool>(
          context: context,
          child: AlertDialog(
            title: t.app.confirmQuit,
            actions: [
              TextButton(
                onPressed: () => Navigator.pop(context, true),
                child: Text(t.app.quit),
              ),
              TextButton(
                onPressed: () => Navigator.pop(context, false),
                child: Text(t.common.cancel),
              ),
            ],
            child: Text(
              [
                if (busy) t.app.operationInterrupted,
                if (building) t.app.gradleWillStop,
                if (running) t.app.gameWillKeepRunning,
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
        return leave == true && !pendingWrites.busy
            ? AppExitResponse.exit
            : AppExitResponse.cancel;
      },
    );
    load();
  }

  @override
  void dispose() {
    _preferences.removeListener(_syncAppIcon);
    WidgetsBinding.instance.removeObserver(this);
    if (Platform.isMacOS) _titlebar.setMethodCallHandler(null);
    gameWatch?.cancel();
    transfers.dispose();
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

  Future<void> load() async {
    try {
      final config = await settingsGet(preview: _preview);
      if (!mounted) return;
      _preferences.value = config;
      final games = await runningGames(preview: _preview);
      final instances = await listInstances(preview: _preview);
      final clients =
          games.any((game) => !instances.any((row) => row.id == game.id))
          ? await developmentInstances(preview: _preview)
          : const <Instance>[];
      final users = await accountsList(preview: _preview);
      final source = await mirrorEnabled(preview: _preview);
      if (!mounted) return;
      setState(() {
        rows = instances;
        profiles = users;
        mirror = source;
        tabs.restore(rows, games);
        tabs.restore(clients, games, development: true);
        startup = const AsyncSnapshot.withData(ConnectionState.done, null);
      });
      scheduleWatch();
    } catch (e, stack) {
      if (!mounted) return;
      setState(() {
        startup = AsyncSnapshot.withError(ConnectionState.done, e, stack);
      });
    }
  }

  Widget startupView() {
    final failure = startup.error;
    if (failure == null) return const Center(child: ActivityIndicator.page());
    return Center(
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          spacing: 8,
          children: [
            Semantics(
              liveRegion: true,
              child: Text(
                _message(failure),
                textAlign: TextAlign.center,
                maxLines: 3,
                overflow: TextOverflow.ellipsis,
              ),
            ),
            TextButton(
              onPressed: () {
                if (!startup.hasError) return;
                setState(() => startup = const AsyncSnapshot.waiting());
                load();
              },
              child: Text(t.common.retry),
            ),
          ],
        ),
      ),
    );
  }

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
        final ended = <GameSession>[];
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

  void go(SessionDestination next, {bool showClient = false}) {
    if (!mounted || !tabs.select(next)) return;
    if (next == LauncherPage.projects) openedGradle = true;
    setState(() {
      drawer = null;
      error = note = null;
    });
    if (next case GameSession(gamePid: final pid?)
        when !next.development || showClient) {
      windowAction(next, pid);
    }
  }

  void cycleGame({required bool reverse}) {
    final next = tabs.nextRunning(reverse: reverse);
    if (next != null) go(next, showClient: true);
  }

  void select(Instance row, LauncherPage next) {
    selected = row.id;
    go(next);
  }

  void add([_SourceAction action = _SourceAction.create]) => guard(() async {
    final created = await switch (action) {
      _SourceAction.create => showFloatingDialog<Instance>(
        context: context,
        dismissible: false,
        child: _NewInstance(submit: submitDownload, catalog: catalog),
      ),
      _SourceAction.pack => modpack.importPack(
        context,
        _preview,
        submitDownload,
      ),
    };
    if (created != null && mounted) {
      await refresh(created.id);
      if (mounted) go(LauncherPage.home);
    }
  });
  Profile? get user => profiles.where((p) => p.selected).firstOrNull;
  Future<void> login() => guard(() async {
    if (signingIn) return;
    setState(() => signingIn = true);
    try {
      profiles = await signIn(preview: _preview);
    } catch (failure) {
      if (!_isBridgeError(failure)) rethrow;
      final message = _message(failure);
      if (message != 'Sign-in cancelled' && message != 'Sign-in cancelled.') {
        rethrow;
      }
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
      if (tabs.page == LauncherPage.library) {
        go(tabs.sessions[clients.first.id]!);
      }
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
    LaunchMode mode = LaunchMode.online,
    String? server,
    WorldTarget? world,
    String? worldName,
  }) {
    final existing = tabs.sessions[row.id];
    if (existing != null &&
        existing.failure == null &&
        (server != null || world != null) &&
        (existing.server != server ||
            existing.world?.worldId != world?.worldId)) {
      setState(() => error = t.app.closeActiveSession(instance: row.name));
      return;
    }
    if (existing == null && tabs.preparing) {
      setState(() => error = t.app.waitForLaunch);
      return;
    }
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
      world: world,
      worldName: worldName,
      onMissingAccount: () => drawer = _Tool.accounts,
    );
    setState(() => error = note = null);
  }

  Future<void> run(GameSession session) async {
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
        worldId: session.world?.worldId,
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
        note = t.app.instanceVerified(instance: row.name);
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

  void stop(GameSession session, SessionStop action) {
    if (!tabs.isCurrent(session) || session.stopping != null) return;
    if (action == SessionStop.pause ? !session.canPause : !session.canCancel) {
      return;
    }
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

  void restart(GameSession session) {
    if (session.account != null && session.account!.id != user?.id) {
      setState(
        () => error = session.paused
            ? t.app.switchAccountToResume
            : t.app.switchAccountToRetry,
      );
      return;
    }
    if (!tabs.restart(session)) return;
    setState(() {
      drawer = null;
      error = note = null;
    });
  }

  void close(GameSession session) {
    if (!session.removable) return;
    setState(() => tabs.close(session));
  }

  Widget clientOverview(List<GameSession> clients, GameSession current) {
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
      final target = client.row.server ?? t.common.mainMenu;
      final status = '$target (${client.clientStatus})';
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
                  '${client.title} (${client.modeLabel})\n$status\n${_description(client.row)}',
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
          final columns = clientColumns(clients.length, constraints.maxWidth);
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

  Widget sessionView(GameSession session) {
    final row =
        rows.where((r) => r.id == session.row.id).firstOrNull ?? session.row;
    final event = session.progress;
    final stopping = session.stopping != null;
    final busy = tabs.preparing;
    final clients = session.development
        ? tabs.clients.toList(growable: false)
        : const <GameSession>[];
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
                              ?session.worldName,
                              if (session.development)
                                session.row.server ?? t.common.mainMenu
                              else
                                ?session.account?.name,
                              _description(row),
                              session.stageText,
                            ].join(t.common.listSeparator),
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
                  child: Text(t.app.compareLogs),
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
                        key: ValueKey((SessionStop.pause, stopping)),
                        onPressed: stopping
                            ? null
                            : () => stop(session, SessionStop.pause),
                        child: Text(t.common.pause),
                      ),
                    TextButton(
                      key: ValueKey((SessionStop.cancel, stopping)),
                      onPressed: stopping
                          ? null
                          : session.removable
                          ? () => close(session)
                          : () => stop(session, SessionStop.cancel),
                      child: Text(t.common.cancel),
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
                    child: Text(t.common.close),
                  ),
                ],
              ),
            ],
            if (session.running) gameControls(session),
            if (session.progress?.stage == Stage.running)
              Expanded(
                child: _Logs(
                  key: ValueKey((
                    session,
                    session.failure,
                    modRevision[row.id],
                  )),
                  row: row,
                  locked: busy || session.running,
                  live: session.running,
                  submit: submitDownload,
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
          final problem = offlineNameError(name, profiles);
          return AlertDialog(
            title: t.common.addOfflineAccount,
            hasFields: true,
            actions: [
              TextButton(
                onPressed: () => Navigator.pop(context),
                child: Text(t.common.cancel),
              ),
              FilledButton(
                key: ValueKey(problem == null),
                onPressed: problem == null
                    ? () => Navigator.pop(context, name)
                    : null,
                child: Text(t.app.add),
              ),
            ],
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              spacing: 8,
              children: [
                Semantics(
                  label: t.app.playerName,
                  child: TextFormField(
                    autofocus: true,
                    onEditingComplete: () {
                      if (offlineNameError(name, profiles) == null) {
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

  Widget settings() => _PreferencesPanel(
    config: _preferences.value!,
    guard: guard,
    locked: tabs.sessions.isNotEmpty || transfers.busy,
    mirror: mirror,
    onMirror: (value) => guard(() async {
      await setMirror(preview: _preview, enabled: value);
      if (mounted) setState(() => mirror = value);
    }),
    onGradle: () => go(LauncherPage.projects),
  );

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
        _ToolDrawer(
          tool: drawer,
          close: () => showTool(null),
          background: RepaintBoundary(
            child: LiquidGlassScope(
              enabled: page == LauncherPage.home,
              quality: LiquidGlassQuality.standard,
              child: LiquidGlassHost(
                enabled: page == LauncherPage.home,
                child: Stack(
                  fit: StackFit.expand,
                  children: [
                    _WorkspaceDeck(
                      current: page is LauncherPage ? page : null,
                      pages: [
                        startup.connectionState == ConnectionState.waiting ||
                                startup.hasError
                            ? startupView()
                            : current == null
                            ? Center(
                                child: SizedBox(
                                  width: 260,
                                  child: _AddActions(
                                    add: add,
                                    importFolder: () => libraryKey.currentState
                                        ?.importInstance(),
                                  ),
                                ),
                              )
                            : Home(
                                current: current,
                                recent: recent,
                                coverPath: current.coverPath,
                                onEdit: () {
                                  libraryKey.currentState?.showDetail();
                                  select(current, LauncherPage.library);
                                },
                                onSelect: (r) => select(r, LauncherPage.home),
                                playLabel:
                                    session?.stageText ??
                                    (user == null
                                        ? t.common.signIn
                                        : t.app.play),
                                onPlay: preparing && session == null
                                    ? null
                                    : () => play(current),
                              ),
                        Padding(
                          padding: const EdgeInsets.only(top: 64),
                          child: _Library(
                            key: libraryKey,
                            rows: rows,
                            profiles: profiles,
                            resources: tabs.resources,
                            onAccounts: () => showTool(_Tool.accounts),
                            notify: (message) => setState(() => note = message),
                            current: current,
                            modRevision: modRevision[current?.id] ?? 0,
                            visible: page == LauncherPage.library,
                            submit: submitDownload,
                            locked:
                                preparing ||
                                session?.running == true ||
                                session?.paused == true,
                            onSelect: (r) => select(r, LauncherPage.library),
                            onHome: (r) => select(r, LauncherPage.home),
                            onChange: refresh,
                            onPlay: play,
                            onDevelop: develop,
                            onAdd: add,
                            guard: guard,
                          ),
                        ),
                        if (openedGradle)
                          Padding(
                            padding: const EdgeInsets.only(top: 64),
                            child: _Projects(key: projectsKey),
                          ),
                      ],
                    ),
                    if (page is GameSession)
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
                        downloadTarget: downloadTarget,
                        transfers: transfers,
                        tabs: tabs,
                        go: go,
                        showTool: showTool,
                        overArtwork:
                            page == LauncherPage.home && current != null,
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
          child: switch (drawer) {
            _Tool.accounts => _AccountsPanel(
              profiles: profiles,
              working: tabs.preparing,
              signingIn: signingIn,
              login: login,
              cancel: cancelLogin,
              offline: addOfflinePlayer,
              choose: choose,
              guard: guard,
            ),
            _Tool.settings =>
              _preferences.value == null ? startupView() : settings(),
            _Tool.downloads => ListenableBuilder(
              listenable: transfers,
              builder: (_, _) => downloads(),
            ),
            null => null,
          },
        ),
        if (failedDownload case final job?
            when transfers.jobs.contains(job) && drawer != _Tool.downloads)
          Positioned(
            bottom: 10,
            left: 16,
            right: 16,
            child: ListenableBuilder(
              listenable: transfers,
              builder: (_, _) {
                if (!transfers.jobs.contains(job)) {
                  return const SizedBox.shrink();
                }
                final message = '${job.request.name}: ${job.error}';
                return Card(
                  inert: true,
                  isError: true,
                  child: ListRow(
                    title: Semantics(
                      liveRegion: true,
                      child: Tooltip(
                        message: message,
                        child: Text(
                          message,
                          maxLines: 3,
                          overflow: TextOverflow.ellipsis,
                        ),
                      ),
                    ),
                    trailing: Row(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        TextButton(
                          onPressed: () {
                            setState(() => failedDownload = null);
                            showTool(_Tool.downloads);
                          },
                          child: Text(t.common.details),
                        ),
                        TextButton(
                          onPressed: () {
                            setState(() => failedDownload = null);
                            transfers.retry(job);
                          },
                          child: Text(t.common.retry),
                        ),
                        _DismissButton(
                          label: t.common.close,
                          color: context.colorScheme.onErrorContainer,
                          onPressed: () =>
                              setState(() => failedDownload = null),
                        ),
                      ],
                    ),
                  ),
                );
              },
            ),
          )
        else if (error != null || note != null)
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
                trailing: _DismissButton(
                  label: t.common.close,
                  color: error != null
                      ? context.colorScheme.onErrorContainer
                      : context.colorScheme.onSurface,
                  onPressed: () => setState(() {
                    error = note = null;
                  }),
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
          if (page == LauncherPage.library) ...{
            const SingleActivator(LogicalKeyboardKey.keyF, meta: true): () =>
                libraryKey.currentState?.find(),
            const SingleActivator(LogicalKeyboardKey.keyF, control: true): () =>
                libraryKey.currentState?.find(),
          },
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
        child: Surface(
          color: SurfaceLevel.page.colorOf(context.colorScheme),
          child: content,
        ),
      ),
    );
  }
}
