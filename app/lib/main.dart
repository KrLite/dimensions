import 'dart:io';
import 'dart:ui' show AppExitResponse;

import 'package:file_selector/file_selector.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge.dart'
    show AnyhowException;
import 'package:prism_ui/prism_ui.dart';

import 'home.dart';
import 'mods.dart';
import 'pack.dart';
import 'src/rust/api.dart';
import 'src/rust/frb_generated.dart';
import 'strings.dart';

part 'create.dart';
part 'library.dart';

const _preview = kDebugMode && bool.fromEnvironment('DIMENSIONS_PREVIEW');
String _message(Object e) => e is AnyhowException ? e.message : e.toString();

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  await RustLib.init();
  runApp(
    PrismApp(
      title: _preview ? 'Dimensions Preview' : 'Dimensions',
      debugShowCheckedModeBanner: false,
      localizationsDelegates: const [PrismStrings()],
      builder: (context, child) => ViewScope(
        size: MediaQuery.sizeOf(context),
        isMobile: false,
        child: child!,
      ),
      home: const Workspace(),
    ),
  );
}

enum _Page { home, library, settings, session }

class Workspace extends StatefulWidget {
  const Workspace({super.key});
  @override
  State<Workspace> createState() => _WorkspaceState();
}

class _WorkspaceState extends State<Workspace> {
  List<Instance> rows = [];
  List<Profile> profiles = [];
  _Page page = _Page.home, origin = _Page.home;
  String? selected, error, failure, note;
  bool loading = true,
      mirror = false,
      signingIn = false,
      cancelling = false,
      working = false;
  Instance? session;
  String? player;
  Progress? progress;
  late final AppLifecycleListener lifecycle;

  @override
  void initState() {
    super.initState();
    lifecycle = AppLifecycleListener(
      onExitRequested: () async {
        if (!working && !signingIn) return AppExitResponse.exit;
        final leave = await showFloatingDialog<bool>(
          context: context,
          child: AlertDialog(
            title: 'Quit Dimensions?',
            actions: [
              TextButton(
                onPressed: () => Navigator.pop(context, true),
                child: const Text('Quit'),
              ),
              TextButton(
                onPressed: () => Navigator.pop(context, false),
                child: const Text('Cancel'),
              ),
            ],
            child: Text(
              progress?.stage == Stage.running
                  ? 'Minecraft will keep running in its own window.'
                  : 'This interrupts the current operation.',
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
    final instances = await listInstances(preview: _preview);
    final users = await accountsList(preview: _preview);
    final source = await mirrorEnabled(preview: _preview);
    if (mounted) {
      setState(() {
        rows = instances;
        profiles = users;
        mirror = source;
        loading = false;
      });
    }
  });
  Future<void> refresh([String? id]) async {
    final instances = await listInstances(preview: _preview);
    if (mounted) {
      setState(() {
        rows = instances;
        selected = id ?? selected;
      });
    }
  }

  void go(_Page next) => setState(() {
    page = next;
    error = note = null;
  });
  void select(Instance row, _Page next) {
    selected = row.id;
    go(next);
  }

  void add({bool pack = false}) => guard(() async {
    final created = pack
        ? await importPack(context, _preview)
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

  void play(Instance row, {bool verify = false}) => guard(() async {
    if (working) return;
    final account = user;
    if (!verify && account == null) {
      go(_Page.settings);
      return;
    }
    if (page != _Page.session) origin = page;
    setState(() {
      session = row;
      working = true;
      progress = null;
      failure = null;
      cancelling = false;
      player = verify ? null : account!.name;
      if (verify) page = _Page.session;
    });
    try {
      await for (final event in launch(
        id: row.id,
        preview: _preview,
        account: verify ? null : account!.id,
        mirror: mirror,
      )) {
        if (!mounted) return;
        setState(() => progress = event);
      }
      if (!mounted) return;
      setState(() {
        if (page == _Page.session) page = origin;
        session = null;
        if (verify && !cancelling) note = '${row.name} verified';
      });
      await refresh();
    } catch (e) {
      if (mounted) {
        setState(() {
          failure = _message(e);
          page = _Page.session;
        });
      }
    } finally {
      if (mounted) {
        setState(() {
          working = false;
          cancelling = false;
        });
      }
    }
  });

  String get stageText => cancelling
      ? 'Cancelling…'
      : switch (progress?.stage) {
          Stage.java => 'Preparing Java',
          Stage.libraries => 'Checking libraries',
          Stage.assets => 'Checking assets',
          Stage.authorizing => 'Verifying account',
          Stage.starting => 'Starting Minecraft',
          Stage.running => 'Running',
          _ => 'Preparing',
        };

  Widget sessionView(Instance row) {
    final event = progress;
    final running = event?.stage == Stage.running;
    return Padding(
      padding: const EdgeInsets.all(24),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: 14,
        children: [
          Text(
            row.name,
            style: const TextStyle(fontSize: 24, fontWeight: FontWeight.bold),
          ),
          Text(
            [?player, _description(row), if (working) stageText].join(' · '),
          ),
          if (working && !running) ...[
            LinearProgressIndicator(
              value: event == null || event.total == 0
                  ? null
                  : event.verified / event.total,
            ),
            if (event != null && event.total > 0)
              Text('${event.verified} / ${event.total}'),
            if (event != null && event.stage != Stage.starting)
              Center(
                child: TextButton(
                  key: ValueKey(cancelling),
                  onPressed: cancelling
                      ? null
                      : () async {
                          setState(() => cancelling = true);
                          if (!await cancelLaunch() && mounted) {
                            setState(() => cancelling = false);
                          }
                        },
                  child: const Text('Cancel'),
                ),
              ),
          ],
          if (failure != null) ...[
            Text(failure!, maxLines: 5, overflow: TextOverflow.ellipsis),
            Row(
              spacing: 8,
              children: [
                FilledButton(
                  onPressed: () => play(row, verify: player == null),
                  child: const Text('Retry'),
                ),
                TextButton(
                  onPressed: () {
                    session = null;
                    go(origin);
                  },
                  child: const Text('Close'),
                ),
              ],
            ),
          ],
          if (running || failure != null) Expanded(child: _Logs(id: row.id)),
        ],
      ),
    );
  }

  Widget settings() => Center(
    child: SingleChildScrollView(
      padding: const EdgeInsets.all(24),
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 560),
        child: Column(
          spacing: 12,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            const Text(
              'Accounts',
              style: TextStyle(fontSize: 22, fontWeight: FontWeight.w600),
            ),
            for (final p in profiles)
              Card(
                inert: true,
                child: ListRow(
                  title: Text(p.name),
                  subtitle: Text(
                    p.selected ? 'Active · Microsoft' : 'Microsoft',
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
                          child: const Text('Use'),
                        ),
                      TextButton(
                        key: ValueKey(('remove', working || signingIn)),
                        onPressed: working || signingIn
                            ? null
                            : () => choose(p, true),
                        child: const Text('Sign out'),
                      ),
                    ],
                  ),
                ),
              ),
            if (signingIn)
              ListRow(
                leading: const ActivityIndicator(size: 20),
                title: const Text('Continue in your browser'),
                trailing: TextButton(
                  onPressed: cancelLogin,
                  child: const Text('Cancel'),
                ),
              )
            else
              Align(
                alignment: Alignment.centerLeft,
                child: FilledButton(
                  key: ValueKey(working),
                  onPressed: working ? null : login,
                  child: const Text('Sign in with Microsoft'),
                ),
              ),
            const SizedBox(height: 8),
            const Text(
              'Game downloads',
              style: TextStyle(fontSize: 18, fontWeight: FontWeight.w600),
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
    final immersive = page == _Page.home && current != null;
    final content = Stack(
      fit: StackFit.expand,
      children: [
        if (page == _Page.home)
          if (loading)
            Center(
              child: error == null
                  ? const ActivityIndicator.page()
                  : TextButton(onPressed: load, child: const Text('Retry')),
            )
          else if (current == null)
            Center(
              child: Wrap(
                spacing: 12,
                children: [
                  FilledButton(
                    onPressed: () => add(),
                    child: const Text('New Instance'),
                  ),
                  TextButton(
                    onPressed: () => add(pack: true),
                    child: const Text('Import Modpack…'),
                  ),
                ],
              ),
            )
          else
            Home(
              current: current,
              recent: recent,
              coverPath: current.coverPath,
              onEdit: () => select(current, _Page.library),
              onSelect: (r) => select(r, _Page.home),
              playLabel: working && current.id == session?.id
                  ? stageText
                  : user == null
                  ? 'Sign in'
                  : 'Play',
              onPlay: working ? () => go(_Page.session) : () => play(current),
            ),
        Positioned.fill(
          key: const ValueKey('library'),
          top: 64,
          child: Offstage(
            offstage: page != _Page.library,
            child: _Library(
              rows: rows,
              current: current,
              locked: working,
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
        if (page == _Page.session && session != null)
          Positioned.fill(top: 64, child: sessionView(session!)),
        Positioned(
          top: 10,
          left: 12,
          right: 12,
          child: Center(
            child: SizedBox(
              width: session == null ? 344 : 520,
              child: ClipRRect(
                borderRadius: BorderRadius.circular(24),
                child: Surface(
                  color: context.colorScheme.surface.withValues(
                    alpha: immersive ? .94 : 1,
                  ),
                  child: SegmentedControl<_Page>(
                    value: page,
                    onChanged: go,
                    segments: [
                      (_Page.home, 'Home'),
                      (_Page.library, 'Library'),
                      (_Page.settings, 'Settings'),
                      if (session != null)
                        (_Page.session, working ? stageText : 'Launch failed'),
                    ],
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
                  child: const Text('Close'),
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
      },
      child: Focus(
        autofocus: true,
        child: Surface(color: context.colorScheme.surface, child: content),
      ),
    );
  }
}
