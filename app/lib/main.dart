import 'dart:async';
import 'dart:io';
import 'dart:math' as math;
import 'dart:ui' as ui;
import 'dart:ui' show AppExitResponse, ImageFilter;

import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart'
    show
        RenderProxySliver,
        SliverConstraints,
        SliverGeometry,
        SliverGridLayout,
        SliverGridGeometry;
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge.dart'
    show AnyhowException;
import 'package:prism_ui/icons/icons.dart';
import 'package:prism_ui/prism_ui.dart';

import 'accent.dart';
import 'app_icon.dart';
import 'app_material.dart';
import 'app_theme.dart';
import 'edge_fade.dart';
import 'empty_state.dart';
import 'environment_recovery.dart';
import 'download_cards.dart';
import 'download_flight.dart';
import 'download_manager.dart';
import 'continue_target.dart';
import 'pack_catalog.dart';
import 'file_dialogs.dart';
import 'filtered_list.dart';
import 'group_combo.dart';
import 'home.dart';
import 'identity.dart';
import 'instance.dart';
import 'mods.dart';
import 'motion.dart';
import 'pack.dart' as modpack;
import 'pending_writes.dart';
import 'selection.dart';
import 'session_navigation.dart';
import 'src/resource_library.dart';
import 'src/rust/api.dart';
import 'src/rust/frb_generated.dart';
import 'strings.dart';
import 'transfer_card.dart';
import 'version_filters.dart';
import 'world_launch.dart';
import 'tabler.dart';

part 'accounts.dart';
part 'skins.dart';
part 'create.dart';
part 'projects.dart';
part 'library.dart';
part 'branch.dart';
part 'library_detail.dart';
part 'inspector_summaries.dart';
part 'library_workspace.dart';
part 'library_removal.dart';
part 'library_groups.dart';
part 'library_menus.dart';
part 'library_canvas.dart';
part 'resources.dart';
part 'resource_actions.dart';
part 'packs.dart';
part 'worlds.dart';
part 'sessions.dart';
part 'session_runtime.dart';
part 'title_bar.dart';
part 'logs.dart';
part 'gallery.dart';
part 'preferences.dart';
part 'accent_picker.dart';
part 'session_view.dart';
part 'transfers.dart';

final _preferences = ValueNotifier<AppSettings?>(null);
final _huePreview = ValueNotifier<int?>(null);

Color _currentSeed(AppSettings? config) {
  if (config == null) return dimensionsPurple;
  final option = Accent.values.byName(config.accent);
  return accentAt(option.hue ?? _huePreview.value ?? config.customHue);
}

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
  runApp(TranslationProvider(child: const DimensionsApp()));
}

class DimensionsApp extends StatefulWidget {
  const DimensionsApp({super.key});

  @override
  State<DimensionsApp> createState() => _DimensionsAppState();
}

class _DimensionsAppState extends State<DimensionsApp> {
  AppMaterial material = AppMaterial.forPlatform(defaultTargetPlatform);

  void cycleMaterial() {
    final styles = AppMaterial.values;
    setState(() => material = styles[(material.index + 1) % styles.length]);
    debugPrint('Dimensions material: ${material.name}');
  }

  @override
  Widget build(BuildContext context) => ValueListenableBuilder<AppSettings?>(
    valueListenable: _preferences,
    child: const Workspace(),
    builder: (context, config, workspace) {
      final seed = _currentSeed(config);
      final locale = TranslationProvider.of(context).locale;
      return MediaQuery.fromView(
        view: View.of(context),
        child: Builder(
          builder: (context) {
            final media = MediaQuery.of(context);
            final mode = media.disableAnimations
                ? 'off'
                : config?.motion ?? 'full';
            return MediaQuery(
              data: media.copyWith(disableAnimations: mode != 'full'),
              child: Motion(
                reduced: mode == 'reduced',
                child: PrismApp(
                  liquidGlass: material.glass,
                  locale: locale.flutterLocale,
                  theme: appTheme(
                    Brightness.light,
                    seed: seed,
                    material: material,
                  ),
                  darkTheme: appTheme(
                    Brightness.dark,
                    seed: seed,
                    material: material,
                  ),
                  themeMode: ThemeMode.values.byName(
                    config?.appearance ?? 'system',
                  ),
                  title: _preview ? t.app.dimensionsPreview : 'Dimensions',
                  debugShowCheckedModeBanner: false,
                  supportedLocales: AppLocaleUtils.supportedLocales,
                  localizationsDelegates: const [
                    PrismStrings(),
                    GlobalWidgetsLocalizations.delegate,
                  ],
                  builder: (context, child) {
                    // Keep fallback punctuation within the same scaled line box.
                    final label = ButtonStyle(
                      textStyle: AppTextStyle.subheadline
                          .of(context, emphasized: true)
                          .copyWith(
                            height: 1.25,
                            leadingDistribution: TextLeadingDistribution.even,
                          ),
                    );
                    final view = MaterialScope(
                      material: material,
                      child: ViewScope(
                        size: MediaQuery.sizeOf(context),
                        isMobile: false,
                        child: ButtonTheme.merge(
                          data: ButtonThemeData(
                            text: label,
                            filled: label,
                            outlined: label,
                          ),
                          child: AccentPreview(child: child!),
                        ),
                      ),
                    );
                    if (!kDebugMode) return view;
                    return CallbackShortcuts(
                      bindings: {
                        const SingleActivator(
                          LogicalKeyboardKey.keyM,
                          shift: true,
                          control: true,
                          includeRepeats: false,
                        ): cycleMaterial,
                      },
                      child: view,
                    );
                  },
                  home: workspace,
                ),
              ),
            );
          },
        ),
      );
    },
  );
}

// PrismApp captures the previous frame on theme changes. Preview inside that
// boundary so dragging never takes a full-window screenshot on every tick.
class AccentPreview extends StatelessWidget {
  const AccentPreview({super.key, required this.child});
  final Widget child;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder<int?>(
    valueListenable: _huePreview,
    child: child,
    builder: (context, hue, body) {
      final base = Theme.of(context);
      return Theme(
        data: hue == null
            ? base
            : appTheme(
                base.brightness,
                seed: accentAt(hue),
                material: AppMaterial.of(context),
              ),
        child: body!,
      );
    },
  );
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
  int skinRevision = 0;
  SessionNavigation? _navigation;

  GameSession? _boundGame(String id, String attempt, int pid) {
    final session = tabs.sessions[id];
    if (!mounted ||
        session == null ||
        session.recoveryAttempt != attempt ||
        !tabs.ownsGame(session, pid)) {
      return null;
    }
    return session;
  }

  void _gameLinkChanged(String id, String attempt, int pid, GameLink state) {
    final session = _boundGame(id, attempt, pid);
    if (session == null || session.link == state) return;
    setState(() => session.link = state);
  }

  void _returnFromGame(String id, String attempt, int pid) {
    final session = _boundGame(id, attempt, pid);
    if (session != null &&
        tabs.focused == session &&
        ModalRoute.of(context)?.isCurrent == true) {
      go(tabs.launcher, showClient: false);
    }
  }

  late final tabs = SessionOwner(
    runtime: _WorkspaceSessionRuntime(
      preview: _preview,
      navigation: _navigation,
    ),
    changed: () {
      if (mounted) setState(() {});
      scheduleWatch();
    },
    failureMessage: _message,
    settled: _sessionSettled,
  );
  _Tool? drawer;

  void showTool(_Tool? tool) {
    returning = null;
    RawTooltip.dismissAllToolTips();
    setState(() {
      drawer = tool;
      if (tool != null && _continuing) {
        _continueTicket++;
        _continuing = false;
      }
    });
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

  final modRevision = <String, int>{};
  final libraryKey = GlobalKey<_LibraryState>();
  late final librarySearch = _LibrarySearch(
    () => libraryKey.currentState?.find(),
  );
  final projectsKey = GlobalKey<_ProjectsState>();
  late bool openedGradle = false;
  void repaired(String id) =>
      setState(() => modRevision[id] = (modRevision[id] ?? 0) + 1);
  String? selected, homeSelected, error, note;
  ContinueTarget? continuation;
  int _continueTicket = 0;
  bool _continuing = false;
  AsyncSnapshot<void> startup = const AsyncSnapshot.waiting();
  bool mirror = false, signingIn = false;
  late final AppLifecycleListener lifecycle;
  final exitBarrier = PendingWriteExitBarrier(pendingWrites);
  Future<void>? loginTask;
  Timer? gameWatch;
  bool checkingSessions = false;
  static const _titlebar = MethodChannel('dev.krlite.dimensions/titlebar');

  final _icon = AppIconController();

  @override
  void didChangePlatformBrightness() => _syncAppIcon();

  @override
  void didChangeLocales(List<Locale>? locales) =>
      applyLanguage(_preferences.value?.language ?? 'system');

  void _syncAppIcon() {
    final config = _preferences.value;
    if (config == null) return;
    unawaited(
      _icon
          .update(
            config,
            WidgetsBinding.instance.platformDispatcher.platformBrightness,
          )
          .catchError((Object e) {
            if (mounted) setState(() => error = _message(e));
          }),
    );
  }

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _preferences.addListener(_syncAppIcon);
    if (Platform.isMacOS) {
      if (gameNavigationAvailable) {
        _navigation = SessionNavigation(_returnFromGame, _gameLinkChanged)
          ..listen();
      }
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
        final ready = await exitBarrier.canExit(
          () => showAppDialog<void>(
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
          ),
        );
        if (!ready || !mounted || pendingWrites.busy) {
          return AppExitResponse.cancel;
        }
        final running = tabs.sessions.values.any(
          (s) => s.running || s.temporarilyUnconfirmed,
        );
        final busy = tabs.preparing || signingIn;
        final gradle = projectsKey.currentState;
        final building = gradle?.busy == true;
        if (!running && !busy && !building) return AppExitResponse.exit;
        final leave = await showAppDialog<bool>(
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
        // Browser interaction isn't a write. On a confirmed quit, cancel it and
        // wait for the native credential/index commit or its rollback to finish.
        if (leave == true && loginTask != null) {
          await cancelLogin();
          await loginTask;
        }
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
    _icon.dispose();
    WidgetsBinding.instance.removeObserver(this);
    if (Platform.isMacOS) _titlebar.setMethodCallHandler(null);
    _navigation?.dispose();
    gameWatch?.cancel();
    librarySearch.dispose();
    tabs.dispose();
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
      final games = await sessionProbes(preview: _preview, tracked: const []);
      String? branchError;
      try {
        await recoverBranches(preview: _preview);
      } on Object catch (failure) {
        if (!_isBridgeError(failure)) rethrow;
        branchError = _message(failure);
      }
      final instances = await listInstances(preview: _preview);
      final users = await accountsList(preview: _preview);
      final source = await mirrorEnabled(preview: _preview);
      final nextContinuation = await continueTarget(preview: _preview);
      if (!mounted) return;
      setState(() {
        rows = instances;
        profiles = users;
        continuation = nextContinuation;
        if (branchError != null) error = branchError;
        mirror = source;
        tabs.restoreProbes(rows, games);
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
    if (failure == null) return const Center(child: AppActivity.page());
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
    if (!mounted ||
        checkingSessions ||
        !tabs.needsRecoveryCheck ||
        gameWatch?.isActive == true) {
      return;
    }
    gameWatch = Timer(const Duration(seconds: 2), recheckSessions);
  }

  Future<void> recheckSessions() async {
    if (checkingSessions || !mounted) return;
    checkingSessions = true;
    gameWatch?.cancel();
    try {
      await tabs.checkRecovery();
    } catch (e) {
      if (mounted) setState(() => error = _message(e));
    } finally {
      checkingSessions = false;
      scheduleWatch();
    }
  }

  int _refreshTicket = 0;
  Future<void> refresh([String? id]) async {
    final ticket = ++_refreshTicket;
    final previousSelection = selected;
    final instances = await listInstances(preview: _preview);
    final nextContinuation = await continueTarget(preview: _preview);
    if (mounted && ticket == _refreshTicket) {
      setState(() {
        rows = instances;
        continuation = nextContinuation;
        if (_continuing) {
          _continueTicket++;
          _continuing = false;
        }
        if (id != null && selected == previousSelection) selected = id;
      });
    }
  }

  void go(SessionDestination next, {bool showClient = true}) {
    if (!mounted || !tabs.select(next)) return;
    returning = null;
    if (next != LauncherPage.home && _continuing) {
      _continueTicket++;
      _continuing = false;
    }
    if (next == LauncherPage.projects) openedGradle = true;
    setState(() {
      drawer = null;
      error = note = null;
    });
    if (next case GameSession(gamePid: final pid?) when showClient) {
      windowAction(next, pid);
    }
  }

  void cycleGame({required bool reverse}) {
    final next = tabs.nextRunning(reverse: reverse);
    if (next != null) go(next);
  }

  void select(Instance row, LauncherPage next) {
    selected = row.id;
    if (next == LauncherPage.home) {
      homeSelected = row.id;
      if (_continuing) {
        _continueTicket++;
        _continuing = false;
      }
    }
    go(next);
  }

  bool adding = false;

  void add([_SourceAction action = _SourceAction.create]) {
    if (adding) return;
    adding = true;
    unawaited(
      guard(() async {
        final created = await switch (action) {
          _SourceAction.create => _showNewInstance(
            context,
            submit: submitDownload,
            catalog: catalog,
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
      }).whenComplete(() => adding = false),
    );
  }

  Profile? get user => profiles.where((p) => p.selected).firstOrNull;
  Future<void> login() =>
      loginTask ??= signInAndRefresh().whenComplete(() => loginTask = null);

  Future<void> signInAndRefresh() => guard(() async {
    if (signingIn) return;
    setState(() => signingIn = true);
    try {
      await updateProfiles(await signIn(preview: _preview));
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

  Instance _activeRow(String id) =>
      rows.where((row) => row.id == id && !row.archived).firstOrNull ??
      (throw t.resources.chooseAvailableInstance);

  Future<void> updateProfiles(List<Profile> next) async {
    if (!mounted) return;
    setState(() => profiles = next);
    final nextTarget = await continueTarget(preview: _preview);
    if (mounted && identical(profiles, next)) {
      setState(() {
        continuation = nextTarget;
        if (_continuing) {
          _continueTicket++;
          _continuing = false;
        }
      });
    }
  }

  Future<bool> _confirmWorld(String title, String message, String action) =>
      _confirmResource(context, title, message, action);

  Future<void> continuePlay(ContinueTarget selectedTarget) async {
    if (_continuing) return;
    final account = user;
    if (account == null) {
      showTool(_Tool.accounts);
      return;
    }
    final accountId = account.id;
    final ticket = ++_continueTicket;
    setState(() {
      _continuing = true;
      error = note = null;
    });
    bool active() =>
        mounted &&
        ticket == _continueTicket &&
        tabs.page == LauncherPage.home &&
        drawer == null &&
        continuation == selectedTarget &&
        user?.id == accountId &&
        !rows.any((row) => !row.archived && row.id == homeSelected);
    try {
      final target = await revalidateContinue(
        preview: _preview,
        target: selectedTarget,
      );
      if (!active()) return;
      final requiredAccount = target.accountId == null
          ? null
          : profiles
                .where((profile) => profile.id == target.accountId)
                .firstOrNull;
      if (target.accountId != null && requiredAccount == null) {
        throw t.resources.savedAccountUnavailable;
      }
      if (target.requiresAccountSelection(account.id)) {
        if (target.serverId == null ||
            await _confirmWorld(
              t.resources.confirmSwitchAccount,
              t.resources.selectAccountToJoin(
                account: requiredAccount!.name,
                server: target.address ?? target.serverId!,
              ),
              t.resources.selectAccount,
            )) {
          if (active()) showTool(_Tool.accounts);
        }
        return;
      }
      final row = _activeRow(target.instanceId);
      if (target.worldId case final worldId?) {
        final launch = await resolveWorldLaunch(
          preview: _preview,
          id: worldId,
          name: target.worldLabel.isEmpty ? t.common.world : target.worldLabel,
          instanceId: row.id,
          targetRow: _activeRow,
          confirm: _confirmWorld,
          active: active,
          onCopied: () async {
            if (mounted) await libraryKey.currentState?.loadCatalog();
          },
        );
        if (!active() || launch == null) return;
        play(launch.row, world: launch.target, worldName: launch.title);
        return;
      }
      if (target.serverId != null) {
        final address = target.address;
        if (address == null) throw StateError('Missing server address');
        if (active()) play(row, server: address);
        return;
      }
      if (active()) play(row);
    } catch (failure) {
      if (active()) setState(() => error = _message(failure));
    } finally {
      if (mounted && ticket == _continueTicket) {
        setState(() => _continuing = false);
      }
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
    if (existing != null &&
        (existing.running || existing.temporarilyUnconfirmed)) {
      go(existing);
      return;
    }
    if (tabs.page == LauncherPage.library) {
      libraryKey.currentState?.rememberSource();
    }
    final opened = tabs.open(
      row,
      user,
      mirror,
      mode: mode,
      server: server,
      world: world,
      worldName: worldName,
      onMissingAccount: () => drawer = _Tool.accounts,
    );
    if (opened != null && opened.origin != null) {
      opened.returnFocus = libraryKey.currentState?.sourceFocus;
    }
    setState(() => error = note = null);
  }

  void _sessionSettled(GameSession session, String? failure) {
    if (!mounted) return;
    _restoreSource(session);
    if (session.verify &&
        failure == null &&
        !session.paused &&
        session.stopping == null) {
      note = t.app.instanceVerified(instance: session.row.name);
    }
    if (!session.paused && session.failure == null) {
      unawaited(
        refresh().catchError((Object e) {
          if (mounted) setState(() => error = _message(e));
        }),
      );
    }
  }

  void stop(GameSession session, SessionStop action) {
    if (!tabs.canRequestStop(session, action)) return;
    unawaited(
      guard(() async {
        await tabs.requestStop(session, action);
      }),
    );
  }

  void restart(GameSession session, {bool repair = false}) {
    if (session.account != null && session.account!.id != user?.id) {
      setState(
        () => error = session.paused
            ? t.app.switchAccountToResume
            : t.app.switchAccountToRetry,
      );
      return;
    }
    if (!tabs.restart(session, repair: repair)) return;
    setState(() {
      drawer = null;
      error = note = null;
    });
  }

  void close(GameSession session) {
    if (!session.removable) return;
    setState(() => tabs.close(session));
    _restoreSource(session);
  }

  GameSession? returning;

  void _restoreSource(GameSession session) {
    if (!session.returnedToSource ||
        tabs.isCurrent(session) ||
        tabs.page != LauncherPage.library ||
        session.origin == null) {
      return;
    }
    final list = tabs.resources[ResourceKind.instances];
    if (tabs.resources.section == ResourceKind.instances &&
        list.selection.isNotEmpty) {
      selected = list.selection.first;
    }
    if (session.returnFocus == null ||
        drawer != null ||
        ModalRoute.of(context)?.isCurrent != true) {
      return;
    }
    returning = session;
    WidgetsBinding.instance.addPostFrameCallback((_) => restoreFocus());
  }

  void restoreFocus() {
    final session = returning;
    if (!mounted || session == null) return;
    if (tabs.page != LauncherPage.library ||
        drawer != null ||
        ModalRoute.of(context)?.isCurrent != true) {
      returning = null;
      return;
    }
    if (libraryKey.currentState?.focusSource(session.returnFocus) == true) {
      returning = null;
    }
  }

  void addOfflinePlayer() => guard(() async {
    var name = '';
    final result = await showAppDialog<String>(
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
                AnimatedSwitcher(
                  duration: context.motionDuration(
                    const Duration(milliseconds: 200),
                  ),
                  switchInCurve: Curves.easeOutCubic,
                  switchOutCurve: Curves.easeInCubic,
                  transitionBuilder: (child, animation) => SizeTransition(
                    sizeFactor: animation,
                    child: FadeTransition(opacity: animation, child: child),
                  ),
                  child: problem == null
                      ? null
                      : Padding(
                          padding: const EdgeInsets.only(top: 8),
                          child: Text(problem),
                        ),
                ),
              ],
            ),
          );
        },
      ),
    );
    if (result == null || !mounted) return;
    final next = await pendingWrites.run(
      () => createOfflineAccount(preview: _preview, name: result),
    );
    await updateProfiles(next);
  });

  Widget settings() => _PreferencesPanel(
    config: _preferences.value!,
    guard: guard,
    locked: tabs.sessions.isNotEmpty || transfers.busy,
    mirror: mirror,
    onMirror: (value) => guard(() async {
      await pendingWrites.run(
        () => setMirror(preview: _preview, enabled: value),
      );
      if (mounted) setState(() => mirror = value);
    }),
    onGradle: () => go(LauncherPage.projects),
  );

  void choose(Profile p, bool remove) => guard(() async {
    final next = await pendingWrites.run(
      () => chooseProfile(preview: _preview, id: p.id, remove: remove),
    );
    await updateProfiles(next);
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
    final page = tabs.page;
    final libraryCurrent =
        active.where((row) => row.id == selected).firstOrNull ??
        recent.firstOrNull ??
        active.firstOrNull;
    final homeCurrent = homeInstance(
      active,
      recent,
      homeSelected,
      continuation,
    );
    final current = homeCurrent;
    final librarySession = tabs.sessions[libraryCurrent?.id];
    final explicitlySelected = active.any((row) => row.id == homeSelected);
    final continueFromHome =
        !explicitlySelected && continuation?.instanceId == homeCurrent?.id;
    final session = tabs.sessions[current?.id];
    final preparing = tabs.preparing;
    final content = Stack(
      fit: StackFit.expand,
      children: [
        _ToolDrawer(
          tool: drawer,
          transfers: transfers,
          close: () => showTool(null),
          background: RepaintBoundary(
            child: Stack(
              fit: StackFit.expand,
              children: [
                _WorkspaceDeck(
                  current: tabs.launcher,
                  session: page is GameSession
                      ? KeyedSubtree(
                          key: ObjectKey(page),
                          child: sessionView(page),
                        )
                      : null,
                  onEnd: restoreFocus,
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
                                importFolder: () =>
                                    libraryKey.currentState?.importInstance(),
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
                                    : continueFromHome
                                    ? switch (continuation!) {
                                        ContinueTarget(
                                          worldId: final String _,
                                        ) =>
                                          t.home.continueWorld(
                                            name:
                                                continuation!.worldLabel.isEmpty
                                                ? t.common.world
                                                : continuation!.worldLabel,
                                          ),
                                        ContinueTarget(
                                          serverId: final String _,
                                        ) =>
                                          t.home.joinServer(
                                            name: continuation!.serverLabel,
                                          ),
                                        _ => t.app.play,
                                      }
                                    : t.app.play),
                            onPlay: preparing || _continuing || session != null
                                ? session == null
                                      ? null
                                      : () => play(current)
                                : continueFromHome
                                ? () => continuePlay(continuation!)
                                : () => play(current),
                          ),
                    Padding(
                      padding: const EdgeInsets.only(top: 64),
                      child: _Library(
                        key: libraryKey,
                        search: librarySearch,
                        rows: rows,
                        profiles: profiles,
                        resources: tabs.resources,
                        onAccounts: () => showTool(_Tool.accounts),
                        notify: (message) => setState(() => note = message),
                        current: libraryCurrent,
                        modRevision: modRevision[libraryCurrent?.id] ?? 0,
                        visible: page == LauncherPage.library,
                        submit: submitDownload,
                        locked:
                            preparing ||
                            librarySession?.running == true ||
                            librarySession?.temporarilyUnconfirmed == true ||
                            librarySession?.paused == true,
                        onSelect: (r) => select(r, LauncherPage.library),
                        onHome: (r) => select(r, LauncherPage.home),
                        onChange: refresh,
                        onPlay: play,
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
                    search: librarySearch,
                    account: switch (user) {
                      null => const GlyphIcon(Tabler.user),
                      final profile => _PlayerHead.toolbar(
                        profile,
                        key: ValueKey((
                          profile.id,
                          profile.local,
                          skinRevision,
                        )),
                      ),
                    },
                    downloadTarget: downloadTarget,
                    transfers: transfers,
                    tabs: tabs,
                    go: go,
                    showTool: showTool,
                    overArtwork: page == LauncherPage.home && current != null,
                  ),
                ),
              ],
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
                return ErrorPalette(
                  child: Card(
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
    return NotificationListener<_SkinChanged>(
      onNotification: (change) {
        if (user?.id == change.id) setState(() => skinRevision++);
        return true;
      },
      child: CallbackShortcuts(
        bindings: {
          if (drawer == null) ...{
            const SingleActivator(LogicalKeyboardKey.keyN, meta: true): () =>
                add(),
            const SingleActivator(LogicalKeyboardKey.keyN, control: true): () =>
                add(),
            if (page == LauncherPage.library) ...{
              const SingleActivator(LogicalKeyboardKey.escape): () =>
                  libraryKey.currentState?.dismiss(),
              const SingleActivator(LogicalKeyboardKey.keyF, meta: true): () =>
                  libraryKey.currentState?.find(),
              const SingleActivator(
                LogicalKeyboardKey.keyF,
                control: true,
              ): () =>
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
        child: FocusScope(
          autofocus: true,
          child: Surface(
            color: SurfaceLevel.page.colorOf(context.colorScheme),
            child: content,
          ),
        ),
      ),
    );
  }
}
