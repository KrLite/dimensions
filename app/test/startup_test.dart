import 'dart:async';
import 'dart:ui' show AppExitResponse;

import 'package:dimensions/app_material.dart';
import 'package:dimensions/home.dart';
import 'package:dimensions/identity.dart';
import 'package:dimensions/main.dart' show Workspace;
import 'package:dimensions/motion.dart';
import 'package:dimensions/pending_writes.dart';
import 'package:dimensions/src/rust/api.dart';
import 'package:dimensions/src/rust/frb_generated.dart';
import 'package:dimensions/strings.dart';
import 'package:dimensions/tabler.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:prism_ui/icons/icons.dart';
import 'package:prism_ui/prism_ui.dart';

import 'ply_checkpoint.dart';

class _Bridge extends Fake implements RustLibApi {
  @override
  Future<void> crateApiRecoverBranches({required bool preview}) async {}

  ContinueTarget? continuation;
  Completer<ContinueTarget>? pendingRevalidate;
  Completer<WorldTarget>? pendingWorld;
  WorldTarget? worldTarget;
  int continueCalls = 0, revalidateCalls = 0, worldCalls = 0, launchCalls = 0;

  @override
  Future<ContinueTarget?> crateApiContinueTarget({
    required bool preview,
  }) async {
    continueCalls++;
    return continuation;
  }

  @override
  Future<ContinueTarget> crateApiRevalidateContinue({
    required bool preview,
    required ContinueTarget target,
  }) {
    revalidateCalls++;
    return pendingRevalidate?.future ?? Future.value(continuation ?? target);
  }

  @override
  Future<WorldTarget> crateApiResolveLibraryWorld({
    required bool preview,
    required String id,
    String? instanceId,
  }) {
    worldCalls++;
    return pendingWorld?.future ??
        Future.value(
          worldTarget ??
              WorldTarget(
                instanceId: instanceId ?? continuation!.instanceId,
                worldId: id,
                folder: 'Valley',
                direct: true,
                requiresCopy: false,
              ),
        );
  }

  String? failure;
  String signInError = 'Sign-in unavailable';
  Completer<OfflineSkin>? pendingSkin;
  List<SessionProbe>? recovery;
  Completer<List<SessionProbe>>? pendingProbe;
  int probeCount = 0;
  StreamController<Progress>? launchEvents;
  final requests =
      <({String id, String? account, bool offline, bool repair})>[];

  @override
  Stream<Progress> crateApiLaunch({
    String? navigation,
    required String id,
    required bool preview,
    String? account,
    required bool demo,
    required bool offline,
    required bool repair,
    required bool mirror,
    String? server,
    String? worldId,
  }) {
    launchCalls++;
    requests.add((id: id, account: account, offline: offline, repair: repair));
    return (launchEvents ??= StreamController<Progress>()).stream;
  }

  static const emptyLog = SessionReport(
    text: '',
    culprit: -1,
    issues: [],
    advice: '',
  );
  SessionReport history = emptyLog;
  @override
  Future<SessionReport> crateApiSessionLog({
    required bool preview,
    required String id,
  }) async => history;
  @override
  Future<SessionReport> crateApiCompleteSessionLog({
    required bool preview,
    required String id,
  }) async => history;
  @override
  Future<List<World>> crateApiListWorlds({
    required bool preview,
    required String id,
  }) async => const [
    World(
      folder: 'Valley',
      name: 'Valley',
      modified: 1740000000,
      backup: false,
    ),
    World(folder: 'Backup', name: 'Backup', modified: 1740000000, backup: true),
  ];
  @override
  Future<List<GameMod>> crateApiListMods({
    required bool preview,
    required String id,
  }) async => const [];
  String? openedFolder;
  @override
  Future<void> crateApiOpenFolder({
    required bool preview,
    required String id,
    required bool screenshots,
  }) async {
    openedFolder = id;
  }

  @override
  Future<Instance> crateApiUpdateInstance({
    required String id,
    required String name,
    required int memoryMb,
    required bool archived,
    required bool pinned,
    required bool preview,
  }) async {
    final updated = Instance(
      id: id,
      name: name,
      version: '26.3',
      loader: 'Vanilla',
      memoryMb: memoryMb,
      archived: archived,
      pinned: pinned,
      lastPlayed: 0,
    );
    instances = [
      for (final i in instances)
        if (i.id == id) updated else i,
    ];
    return updated;
  }

  Instance? legacyArchive;
  bool archiveConflict = false;

  @override
  Future<ArchiveMerge> crateApiMergeInstanceArchive({
    required bool preview,
  }) async {
    final row = legacyArchive;
    if (row == null) return const ArchiveMerge(changed: false, blocked: []);
    if (archiveConflict) {
      return ArchiveMerge(changed: false, blocked: [row.name]);
    }
    instances = [...instances, row];
    legacyArchive = null;
    return const ArchiveMerge(changed: true, blocked: []);
  }

  @override
  Future<void> crateApiBatchArchive({
    required bool preview,
    required List<String> ids,
    required bool archived,
  }) async {
    for (final row in instances.where((row) => ids.contains(row.id))) {
      await crateApiUpdateInstance(
        preview: preview,
        id: row.id,
        name: row.name,
        memoryMb: row.memoryMb,
        archived: archived,
        pinned: false,
      );
    }
  }

  @override
  Future<RemovalPreview> crateApiPreviewInstanceRemoval({
    required bool preview,
    required String id,
    String? target,
  }) async => RemovalPreview(
    instanceId: id,
    name: 'Old Map',
    target: target,
    fingerprint: target == null ? 'initial' : 'reviewed',
    worlds: const [
      RemovalWorld(
        id: 'a',
        name: 'Private',
        folder: 'Private',
        independent: false,
      ),
      RemovalWorld(
        id: 'b',
        name: 'Island',
        folder: 'Island',
        independent: true,
      ),
    ],
  );
  @override
  Future<void> crateApiDeleteArchivedInstance({
    required bool preview,
    required String id,
    String? target,
    required String fingerprint,
    required List<String> confirmedPrivate,
  }) async {
    expect(target, 'other');
    expect(fingerprint, 'reviewed');
    expect(confirmedPrivate, ['a']);
    expect(instances.singleWhere((i) => i.id == id).archived, isTrue);
    instances = instances.where((i) => i.id != id).toList();
  }

  List<Instance> instances = [];

  @override
  Future<List<String>> crateApiPanorama({
    required bool preview,
    required String version,
  }) async => [];

  Future<T> read<T>(String step, T value) async {
    if (step == failure) throw '$step unavailable';
    return value;
  }

  @override
  Future<AppSettings> crateApiSettingsGet({required bool preview}) => read(
    'settings',
    const AppSettings(
      accent: 'purple',
      customHue: 261,
      appIcon: 'obsidian',
      darkAppIcon: 'obsidian',
      useDarkAppIcon: false,
      language: 'system',
      appearance: 'system',
      motion: 'off',
      memoryMb: 2048,
      javaRuntimes: [],
      games: '',
    ),
  );

  @override
  Future<List<SessionProbe>> crateApiSessionProbes({
    required bool preview,
    required List<TrackedSession> tracked,
  }) {
    probeCount++;
    return pendingProbe?.future ??
        read(
          'games',
          recovery ??
              const [
                SessionProbe(
                  id: 'client',
                  attempt: 'initial',
                  pid: 42,
                  started: 1,
                  demo: false,
                  ownership: SessionOwnership.owned,
                  settlement: SessionSettlement.pending,
                ),
              ],
        );
  }

  @override
  Future<List<Instance>> crateApiListInstances({required bool preview}) =>
      read('instances', instances);

  List<Profile> profiles = const [
    Profile(id: 'local', name: 'Alex', selected: true, local: true),
    Profile(
      id: '00000000000000000000000000000000',
      name: 'Steve',
      selected: false,
      local: false,
    ),
  ];

  @override
  Future<List<Profile>> crateApiAccountsList({required bool preview}) =>
      read('accounts', profiles);

  @override
  Future<List<Profile>> crateApiChooseProfile({
    required bool preview,
    required String id,
    required bool remove,
  }) async {
    profiles = [
      for (final profile in profiles)
        Profile(
          id: profile.id,
          name: profile.name,
          selected: !remove && profile.id == id,
          local: profile.local,
        ),
    ];
    return profiles;
  }

  @override
  Future<bool> crateApiMirrorEnabled({required bool preview}) =>
      read('mirror', false);

  @override
  Future<List<LocalPack>> crateApiListPacks({
    required String id,
    required bool preview,
    required bool shaders,
  }) async => const [];

  @override
  Future<List<String>> crateApiListScreenshots({
    required String id,
    required bool preview,
  }) async => const [];

  final groups = <String, String>{};
  final emptyGroups = <String>{};

  @override
  Future<List<String>> crateApiInstanceGroups({required bool preview}) async =>
      {
        ...emptyGroups,
        ...groups.values.where((name) => name.isNotEmpty),
      }.toList();

  @override
  Future<void> crateApiEditInstanceGroup({
    required bool preview,
    String? previous,
    String? name,
  }) async {
    if (previous != null) {
      emptyGroups.remove(previous);
      groups.updateAll((_, value) => value == previous ? name ?? '' : value);
    }
    if (name != null) emptyGroups.add(name);
  }

  @override
  Future<List<InstanceLayout>> crateApiInstanceLayouts({
    required bool preview,
  }) async => [
    for (final (index, row) in instances.indexed)
      InstanceLayout(
        id: row.id,
        group: groups[row.id] ?? '',
        template: false,
        icon: const [
          'grass',
          'bee',
          'amethyst_block',
          'panda',
          'diamond_sword',
          'bookshelf',
          'cherry_log',
          'chicken',
        ][index % 8],
      ),
  ];

  @override
  Future<void> crateApiGroupInstances({
    required bool preview,
    required List<String> ids,
    required String group,
  }) async {
    for (final id in ids) {
      final old = groups[id];
      if (old != null && old.isNotEmpty) emptyGroups.add(old);
      groups[id] = group;
    }
  }

  @override
  Future<List<Profile>> crateApiSignIn({required bool preview}) async =>
      throw signInError;

  @override
  Future<String?> crateApiAccountSkin({
    required bool preview,
    required String id,
  }) async => throw 'Artwork unavailable';

  @override
  Future<OfflineSkin> crateApiOfflineSkin({
    required bool preview,
    required String id,
  }) => read('skin', const OfflineSkin(name: 'steve', slim: false));

  @override
  Future<OfflineSkin> crateApiSetOfflineSkin({
    required bool preview,
    required String id,
    required String name,
    required bool slim,
    String? path,
  }) =>
      pendingSkin?.future ?? read('save', OfflineSkin(name: name, slim: slim));
}

void main() {
  final bridge = _Bridge();
  setUpAll(() => RustLib.initMock(api: bridge));
  tearDownAll(RustLib.dispose);

  Future<void> open(
    WidgetTester tester, {
    String? failure,
    String motion = 'full',
  }) async {
    bridge.failure = failure;
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      const MethodChannel('dev.krlite.dimensions/icon'),
      (_) async => true,
    );
    await tester.pumpWidget(
      PrismApp(
        localizationsDelegates: const [PrismStrings()],
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context)
              .copyWith(disableAnimations: motion != 'full'),
          child: Motion(
            reduced: motion == 'reduced',
            child: ViewScope(
              size: MediaQuery.sizeOf(context),
              isMobile: false,
              child: child!,
            ),
          ),
        ),
        liquidGlass: LiquidGlassQuality.standard,
        home: const Workspace(),
      ),
    );
    await tester.pumpAndSettle();
  }

  Future<void> tap(WidgetTester tester, Finder target) async {
    await tester.tap(target);
    await tester.pumpAndSettle();
  }

  Future<void> signIn(WidgetTester tester, String failure) async {
    bridge.signInError = failure;
    await tap(tester, find.text('Add account'));
    await tap(tester, find.text('Sign in with Microsoft'));
  }

  for (final step in ['settings', 'games', 'instances', 'accounts', 'mirror']) {
    testWidgets('Home can retry $step after navigating away', (tester) async {
      await open(tester, failure: step);
      expect(find.text('$step unavailable'), findsOneWidget);
      await tap(tester, find.text('Library'));
      await tap(tester, find.text('Home'));
      expect(find.text('$step unavailable'), findsOneWidget);
      bridge.failure = null;
      await tap(tester, find.text('Retry'));
      expect(find.text('New Instance'), findsOneWidget);
      expect(find.text('$step unavailable'), findsNothing);
    });
  }

  testWidgets('continue target waits for probe settlement before first frame', (
    tester,
  ) async {
    bridge.instances = const [
      Instance(
        id: 'owner',
        name: 'Survival',
        version: '26.3',
        loader: 'Vanilla',
        archived: false,
        pinned: false,
        memoryMb: 2048,
        lastPlayed: 1,
      ),
    ];
    bridge.continuation = const ContinueTarget(
      instanceId: 'owner',
      worldId: 'physical-world-id',
      worldName: 'Valley',
    );
    final probes = bridge.pendingProbe = Completer<List<SessionProbe>>();
    final before = bridge.continueCalls;
    addTearDown(() {
      bridge.instances = [];
      bridge.continuation = null;
      bridge.pendingProbe = null;
    });

    await tester.pumpWidget(
      PrismApp(
        localizationsDelegates: const [PrismStrings()],
        builder: (context, child) => ViewScope(
          size: MediaQuery.sizeOf(context),
          isMobile: false,
          child: child!,
        ),
        liquidGlass: LiquidGlassQuality.standard,
        home: const Workspace(),
      ),
    );
    await tester.pump();
    expect(bridge.continueCalls, before);
    expect(find.text('Continue Valley'), findsNothing);
    probes.complete(const []);
    await tester.pumpAndSettle();
    expect(bridge.continueCalls, before + 1);
    expect(find.text('Continue Valley'), findsOneWidget);
    expect(find.bySemanticsLabel('Continue Valley'), findsOneWidget);
    await plyCheckpoint('continue world');
  });

  testWidgets(
    'long continue target is ellipsized visually but announced whole',
    (tester) async {
      const world = 'A very long world name that cannot fit on the main button';
      bridge.instances = const [
        Instance(
          id: 'owner',
          name: 'Survival',
          version: '26.3',
          loader: 'Vanilla',
          archived: false,
          pinned: false,
          memoryMb: 2048,
          lastPlayed: 1,
        ),
      ];
      bridge.recovery = const [];
      bridge.continuation = const ContinueTarget(
        instanceId: 'owner',
        worldId: 'physical-world-id',
        worldName: world,
      );
      addTearDown(() {
        bridge.instances = [];
        bridge.recovery = null;
        bridge.continuation = null;
      });
      await open(tester);
      const label = 'Continue $world';
      expect(find.bySemanticsLabel(label), findsOneWidget);
      final text = tester.widget<Text>(find.text(label));
      expect(text.maxLines, 1);
      expect(text.overflow, TextOverflow.ellipsis);
    },
  );

  testWidgets(
    'library selection does not replace continue, home selection does',
    (tester) async {
      bridge.instances = const [
        Instance(
          id: 'a',
          name: 'Alpha',
          version: '26.3',
          loader: 'Vanilla',
          archived: false,
          pinned: true,
          memoryMb: 2048,
          lastPlayed: 2,
        ),
        Instance(
          id: 'b',
          name: 'Beta',
          version: '26.3',
          loader: 'Vanilla',
          archived: false,
          pinned: false,
          memoryMb: 2048,
          lastPlayed: 1,
        ),
      ];
      bridge.recovery = const [];
      bridge.continuation = const ContinueTarget(instanceId: 'a');
      addTearDown(() {
        bridge.instances = [];
        bridge.recovery = null;
        bridge.continuation = null;
      });
      await open(tester);
      await tap(tester, find.text('Library'));
      await tap(tester, find.text('Beta').hitTestable().first);
      await tap(tester, find.widgetWithText(ConnectedButton, 'Home'));
      expect(tester.widget<Home>(find.byType(Home)).current.id, 'a');
      await tap(
        tester,
        find
            .descendant(of: find.byType(Home), matching: find.text('Beta'))
            .hitTestable()
            .first,
      );
      expect(tester.widget<Home>(find.byType(Home)).current.id, 'b');
    },
  );

  for (final mode in ['full', 'reduced', 'off']) {
    testWidgets(
      'Escape during drawer entry releases the narrow workspace ($mode)',
      (tester) async {
        await open(tester, motion: mode);
        for (final label in [t.common.settings, t.navigation.downloads]) {
          await tester.tap(find.byTooltip(label));
          await tester.pump();
          await tester.pump(const Duration(milliseconds: 55));
          expect(find.text(label), findsOneWidget);
          await tester.sendKeyEvent(LogicalKeyboardKey.escape);
          await tester.pumpAndSettle();
          expect(find.text(label), findsNothing);
          expect(find.byTooltip(label).hitTestable(), findsOneWidget);
        }
      },
    );
    testWidgets('archive transition reverses without an extra dock ($mode)', (
      tester,
    ) async {
      addTearDown(() {
        bridge.instances = [];
        bridge.recovery = null;
      });
      bridge.recovery = const [];
      bridge.instances = [
        for (final archived in [false, true])
          Instance(
            id: '$archived',
            name: archived ? 'Old Realm' : 'Active Realm',
            version: '26.3',
            loader: 'Vanilla',
            archived: archived,
            pinned: false,
            memoryMb: 2048,
            lastPlayed: 0,
          ),
      ];
      await open(tester, motion: mode);
      await tap(tester, find.text('Library'));
      final active = find.text('Active Realm');
      final old = find.text('Old Realm');
      final add = find.text(t.common.newInstance);
      final pane = find
          .ancestor(of: add, matching: find.byType(FloatingPane))
          .first;
      final initial = tester.getRect(pane);
      final origin = tester.getCenter(active);
      Future<void> toggle(String label) async {
        await tester.tap(find.byTooltip(label));
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 55));
      }

      await toggle(t.library.archived);
      expect(add.hitTestable(), findsNothing);
      expect(active.hitTestable(), findsNothing);
      if (mode == 'off') {
        expect(add, findsNothing);
        expect(active, findsNothing);
      } else {
        expect(tester.getSize(pane), initial.size);
        if (mode == 'reduced') {
          expect(tester.getRect(pane), initial);
          expect(tester.getCenter(active), origin);
        } else {
          expect(tester.getRect(pane).left, greaterThan(initial.left));
          expect(tester.getCenter(active).dx, lessThan(origin.dx));
          await plyCheckpoint('archive outgoing');
        }
      }
      await toggle(t.common.allInstances);
      await tester.pumpAndSettle();
      expect(tester.getRect(pane), initial);
      expect(old, findsNothing);
      expect(active.hitTestable(), findsOneWidget);
      await tap(tester, find.byTooltip(t.library.archived));
      expect(add, findsNothing);
      expect(old, findsOneWidget);
      expect(find.byTooltip(t.common.restore).hitTestable(), findsOneWidget);
      if (mode == 'full') await plyCheckpoint('archived');
      await toggle(t.common.allInstances);
      if (mode == 'full') {
        expect(tester.getSize(pane), initial.size);
        await tester.pump(const Duration(milliseconds: 90));
        await plyCheckpoint('archive returning');
      }
      await tester.pumpAndSettle();
      expect(tester.getRect(pane), initial);
      expect(old, findsNothing);
    });
  }

  testWidgets(
    'manage empty groups and move the last member without losing it',
    (tester) async {
      bridge.recovery = const [];
      bridge.instances = const [
        Instance(
          id: 'a',
          name: 'Survival',
          version: '26.3',
          loader: 'Vanilla',
          archived: false,
          pinned: false,
          memoryMb: 2048,
          lastPlayed: 0,
        ),
      ];
      bridge.groups['a'] = 'Original';
      addTearDown(() {
        bridge.groups.clear();
        bridge.emptyGroups.clear();
        bridge.instances = [];
        bridge.recovery = null;
      });
      await open(tester);
      await tap(tester, find.text('Library'));
      Future<void> menu(String label) async {
        await tester.tap(
          find.text(label),
          kind: PointerDeviceKind.mouse,
          buttons: kSecondaryMouseButton,
        );
        await tester.pumpAndSettle();
      }

      Future<void> save(String name) async {
        await tester.enterText(find.byType(EditableText), name);
        await tester.pumpAndSettle();
        await tap(tester, find.text(t.common.save));
      }

      expect(find.text(t.library.ungrouped), findsNothing);
      await tap(tester, find.byTooltip(t.library.addGroup));
      await tester.enterText(find.byType(EditableText), ' Original ');
      await tester.pumpAndSettle();
      expect(find.text(t.library.groupExists), findsOneWidget);
      await save('  Projects  ');
      expect(find.text('Projects'), findsOneWidget);
      await menu('Projects');
      await plyCheckpoint('empty group menu');
      await tap(tester, find.text(t.library.renameGroup));
      await save('Archive tests');
      expect(find.text('Projects'), findsNothing);
      await menu('Survival');
      await plyCheckpoint('instance context menu');
      expect(find.text(t.common.instanceDetails), findsOneWidget);
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      Future<void> move(String target) async {
        final drag = await tester.startGesture(
          tester.getCenter(find.text('Survival')),
          kind: PointerDeviceKind.mouse,
        );
        await drag.moveBy(const Offset(30, 0));
        await tester.pumpAndSettle();
        await drag.moveTo(tester.getCenter(find.text(target)));
        await tester.pumpAndSettle();
        await drag.up();
        await tester.pumpAndSettle();
      }

      await move('Archive tests');
      expect(bridge.groups['a'], 'Archive tests');
      expect(find.text('Original'), findsOneWidget);
      await move(t.library.ungrouped);
      expect(bridge.groups['a'], '');
      expect(
        tester.getCenter(find.text(t.library.ungrouped)).dy,
        lessThan(tester.getCenter(find.text('Archive tests')).dy),
      );
      await move('Archive tests');
      await tap(tester, find.byTooltip(t.library.archived));
      expect(find.text('Original'), findsNothing);
      await tap(tester, find.byTooltip(t.common.allInstances));
      await menu('Original');
      await tap(tester, find.text(t.library.deleteGroup));
      await tap(tester, find.text(t.library.deleteGroup).last);
      expect(find.text('Original'), findsNothing);
      await menu('Archive tests');
      await tap(tester, find.text(t.library.deleteGroup));
      await plyCheckpoint('delete group confirmation');
      await tap(tester, find.text(t.library.deleteGroup).last);
      expect(find.text('Archive tests'), findsNothing);
      expect(find.text(t.library.ungrouped), findsOneWidget);
      expect(find.text('Survival'), findsOneWidget);
    },
  );

  Future<void> loadInstanceIcons(WidgetTester tester) async {
    await tester.pumpWidget(const SizedBox());
    final context = tester.element(find.byType(SizedBox));
    await tester.runAsync(() async {
      final layouts = await bridge.crateApiInstanceLayouts(preview: false);
      await Future.wait([
        for (final icon in layouts.map((row) => row.icon).toSet())
          precacheImage(AssetImage('assets/icons/$icon.png'), context),
      ]);
    });
  }

  testWidgets(
    'a pinned group keeps its height through handoff in both layouts',
    (tester) async {
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = const Size(1000, 670);
      addTearDown(() {
        tester.view.resetPhysicalSize();
        tester.view.resetDevicePixelRatio();
        bridge.instances = [];
        bridge.groups.clear();
        bridge.recovery = null;
      });
      bridge.recovery = const [];
      bridge.instances = [
        for (var i = 0; i < 54; i++)
          Instance(
            id: '$i',
            name: 'Map $i',
            version: '26.3',
            loader: 'Vanilla',
            archived: false,
            pinned: false,
            memoryMb: 2048,
            lastPlayed: 0,
          ),
      ];
      for (var i = 0; i < bridge.instances.length; i++) {
        bridge.groups['$i'] = i < 9
            ? 'Birch'
            : i < 23
            ? 'Dawn'
            : 'Ice';
      }
      await loadInstanceIcons(tester);
      await open(tester);
      await tap(tester, find.text('Library'));
      final heading = find.text('Birch');
      double y(String label) => tester.getCenter(find.text(label)).dy;
      final top = y('Birch');
      final next = y('Dawn');
      await tap(tester, heading);
      final folded = y('Dawn');
      await tester.tap(heading);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 45));
      expect(y('Dawn'), inExclusiveRange(folded, next));
      final lastRow = tester.element(find.text('Map 8'));
      final bottomGap = y('Dawn') - y('Map 8');
      expect(y('Map 8'), inExclusiveRange(top, y('Dawn')));
      await plyCheckpoint('grid opening');
      await tester.pump(const Duration(milliseconds: 290));
      expect(y('Dawn'), closeTo(next, 1));
      await tester.pumpAndSettle();
      expect(y('Dawn'), closeTo(next, .01));
      expect(tester.element(find.text('Map 8')), same(lastRow));
      expect(y('Dawn') - y('Map 8'), closeTo(bottomGap, .01));
      for (final grid in [true, false]) {
        if (!grid) await tap(tester, find.byTooltip(t.library.listView));
        final scroll = Scrollable.of(tester.element(heading)).position;
        final rows = grid ? next - folded : (y('Map 1') - y('Map 0')) * 9;
        scroll.jumpTo(grid ? 54 : 34);
        await tester.pumpAndSettle();
        expect(y('Birch'), top);
        await plyCheckpoint(
          grid ? 'grid under title' : 'paired list under title',
        );
        scroll.jumpTo(rows);
        await tester.pumpAndSettle();
        expect(y('Birch'), closeTo(top, .01));
        scroll.jumpTo(rows + 18);
        await tester.pumpAndSettle();
        expect(y('Birch'), closeTo(top - 18, .01));
        if (!grid) expect(y('Dawn'), top);
        await plyCheckpoint(grid ? 'grid leaving' : 'paired list leaving');
        scroll.jumpTo(0);
        await tester.pumpAndSettle();
      }
      tester.view.physicalSize = const Size(620, 700);
      await tester.pumpAndSettle();
      final single = Scrollable.of(tester.element(heading)).position;
      single.jumpTo(180);
      await tester.pumpAndSettle();
      final visible = y('Map 4');
      final gap = y('Dawn') - y('Map 7');
      await tester.tap(heading);
      await tester.pump();
      expect(y('Map 4'), closeTo(visible, .01));
      await tester.pump(const Duration(milliseconds: 70));
      expect(y('Dawn') - y('Map 7'), closeTo(gap, .01));
      await plyCheckpoint('list closing');
      await tester.tap(heading);
      await tester.pumpAndSettle();
      expect(y('Map 0'), greaterThan(y('Birch')));
      single.jumpTo(300);
      await tester.pumpAndSettle();
      expect(y('Dawn'), greaterThan(y('Map 8')));
      await plyCheckpoint('single list after reversal');
    },
  );

  testWidgets(
    'grouped library keeps the source interactive during inspection',
    (tester) async {
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = const Size(1160, 780);
      addTearDown(() {
        tester.view.resetPhysicalSize();
        tester.view.resetDevicePixelRatio();
        bridge.groups.clear();
        bridge.emptyGroups.clear();
        bridge.instances = [];
        bridge.recovery = null;
      });
      bridge.recovery = const [];
      const names = [
        'Survival',
        'Bee Garden',
        'Vanilla Plus',
        'Bamboo Grove',
        'Skyblock',
        'Create',
        'Cherry Hills',
        'Caverns',
        'Alpine',
        'Test World',
      ];
      bridge.instances = [
        for (final (i, name) in names.indexed)
          Instance(
            id: '$i',
            name: name,
            version: i < 3 ? '26.3' : '1.21.11',
            loader: 'Vanilla',
            archived: false,
            pinned: i == 0,
            memoryMb: 2048,
            lastPlayed: 0,
          ),
      ];
      for (var i = 0; i < names.length; i++) {
        bridge.groups['$i'] = i < 3
            ? 'Adventure'
            : i < 9
            ? 'Creative'
            : '';
      }
      await loadInstanceIcons(tester);
      await open(tester);
      expect(find.byTooltip(t.library.searchInstances), findsNothing);
      await tap(tester, find.text('Library'));
      expect(find.byTooltip(t.library.launchOptions), findsNothing);
      expect(find.text(t.library.ungrouped), findsOneWidget);
      expect(
        tester.getCenter(find.text(t.library.ungrouped)).dy,
        lessThan(tester.getCenter(find.text('Adventure')).dy),
      );
      expect(
        tester.getTopLeft(find.text('Survival')).dy,
        tester.getTopLeft(find.text('Vanilla Plus')).dy,
      );
      await plyCheckpoint('instance grid');
      await tap(tester, find.byTooltip(t.library.archived));
      expect(find.text(t.library.noArchivedInstances), findsOneWidget);
      await tap(tester, find.byTooltip(t.common.allInstances));
      final tools = find.byTooltip(t.library.listView);
      expect(tester.getSize(tools).height, 44);
      final dock = find
          .ancestor(
            of: find.text(t.common.newInstance),
            matching: find.byType(FloatingPane),
          )
          .first;
      final old = tester.getRect(dock);
      await tester.tap(find.byTooltip(t.common.select));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 120));
      final selectionDock = find
          .ancestor(
            of: find.text(t.library.selectVisible),
            matching: find.byType(FloatingPane),
          )
          .first;
      final mid = tester.getRect(selectionDock);
      await plyCheckpoint('selection transition');
      await tester.pumpAndSettle();
      final expanded = tester.getRect(selectionDock);
      expect(mid.right, closeTo(old.right, .1));
      expect(mid.width, inExclusiveRange(old.width, expanded.width));
      await tap(tester, find.text('Bee Garden'));
      await plyCheckpoint('selection');
      await tester.tap(find.byTooltip(t.common.cancel));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 120));
      expect(
        tester.getRect(dock).width,
        inExclusiveRange(old.width, expanded.width),
      );
      await tester.pumpAndSettle();
      expect(tester.getRect(dock), old);
      final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
      addTearDown(mouse.removePointer);
      final importButton = find.byTooltip(t.library.importAction);
      await mouse.addPointer(location: tester.getCenter(importButton));
      await tester.pumpAndSettle();
      await tap(tester, importButton);
      expect(find.text(t.library.chooseModpack), findsOneWidget);
      await mouse.moveTo(const Offset(50, 50));
      await tester.tapAt(const Offset(50, 50));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 160));
      await plyCheckpoint('import closing');
      await tester.pumpAndSettle();
      expect(find.text(t.library.chooseModpack), findsNothing);
      await tap(tester, find.byTooltip(t.library.listView));
      expect(
        tester.getTopLeft(find.text(t.library.ungrouped)).dy,
        tester.getTopLeft(find.text('Adventure')).dy,
      );
      expect(
        tester.getTopLeft(find.text('Vanilla Plus')).dy,
        greaterThan(tester.getTopLeft(find.text('Survival')).dy),
      );
      expect(
        tester.getCenter(find.text('Adventure')).dx,
        greaterThan(tester.getCenter(find.text('Creative')).dx),
      );
      expect(
        tester.getTopLeft(find.text('Bee Garden')).dy,
        greaterThan(tester.getTopLeft(find.text('Survival')).dy),
      );
      await plyCheckpoint('instance list');
      await tester.tap(find.text('Creative'));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 100));
      await plyCheckpoint('folding group');
      await tester.pumpAndSettle();
      expect(find.text('Bamboo Grove'), findsNothing);
      final start = tester.getCenter(find.text('Bee Garden'));
      final drag = await tester.startGesture(
        start,
        kind: PointerDeviceKind.mouse,
      );
      await drag.moveBy(const Offset(30, 0));
      await tester.pump();
      await drag.moveTo(tester.getCenter(find.text('Creative')));
      await tester.pump();
      await drag.up();
      await tester.pumpAndSettle();
      expect(bridge.groups['1'], 'Creative');
      expect(find.text('Bee Garden'), findsNothing);
      await tester.tap(find.text('Creative'));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 85));
      await plyCheckpoint('unfolding group');
      await tester.pumpAndSettle();
      expect(find.text('Bee Garden'), findsOneWidget);
      await tap(tester, find.byTooltip(t.library.gridView));
      final x = tester.getCenter(find.text('Adventure')).dx;
      await tap(tester, find.text(t.library.ungrouped));
      final tile = find.byKey(const ValueKey('2')).first;
      final width = tester.getSize(tile).width;
      final last = find.text('Alpine');
      final y = tester.getCenter(last).dy;
      await tester.tap(find.text('Survival'));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 140));
      final during = tester.getCenter(find.text('Adventure')).dx;
      final midWidth = tester.getSize(tile).width;
      final midY = tester.getCenter(last).dy;
      expect(last.hitTestable(), findsNothing);
      await plyCheckpoint('inspector opening');
      await tester.pumpAndSettle();
      expect(
        during,
        inExclusiveRange(x, tester.getCenter(find.text('Adventure')).dx),
      );
      expect(find.byTooltip(t.library.launchOptions), findsOneWidget);
      expect(find.text('Survival').hitTestable(), findsAtLeastNWidgets(2));
      final endWidth = tester.getSize(tile).width;
      expect(midWidth, inExclusiveRange(width, endWidth));
      expect(midY, inExclusiveRange(y, tester.getCenter(last).dy));
      expect(last.hitTestable(), findsOneWidget);
      await plyCheckpoint('floating inspector');
      await tap(tester, find.byTooltip(t.library.launchOptions));
      expect(find.text(t.library.playOffline), findsOneWidget);
      expect(find.text(t.library.chooseServer), findsOneWidget);
      await plyCheckpoint('launch options');
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      await tap(tester, find.bySemanticsLabel(t.library.packs));
      expect(find.text(t.library.noPacksOrShaders), findsOneWidget);
      await tap(tester, find.text(t.library.openPacks));
      await plyCheckpoint('inspector resources');
      final segments = find.byType(SegmentedControl<bool>);
      final track = tester.getRect(segments);
      for (final right in [false, true]) {
        final label = right
            ? t.resourcePacks.shaders
            : t.resourcePacks.resourcePacks;
        final point = Offset(
          track.left + track.width * (right ? .75 : .25),
          track.center.dy,
        );
        final press = await tester.startGesture(point);
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 90));
        await tester.pump(const Duration(milliseconds: 90));
        await plyCheckpoint('lifted $label');
        // The glass thumb grows beyond the resting track on the selected side.
        final edge = Offset(
          right ? track.right + 6 : track.left - 6,
          track.center.dy,
        );
        var child = tester.renderObject(segments);
        while (child.parent != null) {
          final parent = child.parent!;
          final clip = parent.describeApproximatePaintClip(child);
          if (clip != null) {
            expect(
              MatrixUtils.transformRect(
                parent.getTransformTo(null),
                clip,
              ).contains(edge),
              isTrue,
              reason: '$label clipped by $parent',
            );
          }
          child = parent;
        }
        await press.up();
        await tester.pumpAndSettle();
        await tester.tapAt(
          Offset(track.left + track.width * (right ? .25 : .75), point.dy),
        );
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 50));
        await tester.pump(const Duration(milliseconds: 50));
        await plyCheckpoint('switching from $label');
        await tester.pumpAndSettle();
        expect(
          find.text(
            right ? t.resourcePacks.noResourcePacks : t.resourcePacks.noShaders,
          ),
          findsOneWidget,
        );
      }
      await tap(tester, find.bySemanticsLabel(t.common.screenshots));
      expect(find.text(t.gallery.noScreenshotsYet), findsOneWidget);
      await plyCheckpoint('inspector screenshots');
      await tap(
        tester,
        find.descendant(
          of: find.byType(ConnectedButtonGroup),
          matching: find.bySemanticsLabel(t.common.settings),
        ),
      );
      expect(find.text(t.common.more).hitTestable(), findsOneWidget);
      expect(find.text(t.resourcePacks.noResourcePacks), findsOneWidget);
      await tap(tester, find.byTooltip(t.library.backToLibrary));
      final close = find.byTooltip(t.common.close);
      final panelX = tester.getCenter(close).dx;
      await tester.tap(find.text('Bee Garden'));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 90));
      Finder nameField(String name) => find.byWidgetPredicate(
        (widget) => widget is EditableText && widget.controller.text == name,
      );
      final previousName = nameField('Survival');
      expect(previousName, findsOneWidget);
      expect(previousName.hitTestable(), findsNothing);
      expect(find.text('Survival').hitTestable(), findsOneWidget);
      expect(nameField('Bee Garden'), findsOneWidget);
      await tester.pump(const Duration(milliseconds: 70));
      await plyCheckpoint('switch instance');
      await tester.pumpAndSettle();
      expect(tester.getCenter(close).dx, panelX);
      expect(previousName, findsNothing);
      expect(find.text('Bee Garden').hitTestable(), findsAtLeastNWidgets(2));
      await tester.tap(find.text('Vanilla Plus'));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 75));
      await tester.tap(find.text('Survival'));
      await tester.pumpAndSettle();
      expect(nameField('Survival'), findsOneWidget);
      expect(nameField('Vanilla Plus'), findsNothing);
      expect(nameField('Bee Garden'), findsNothing);
      await tester.tap(close);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 140));
      expect(tester.getSize(tile).width, inExclusiveRange(width, endWidth));
      await tester.pumpAndSettle();
      expect(find.byTooltip(t.library.launchOptions), findsNothing);
      await tester.tap(find.byTooltip(t.library.searchInstances));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 90));
      await plyCheckpoint('search expanding');
      await tester.pumpAndSettle();
      expect(
        find.byTooltip(t.navigation.downloads).hitTestable(),
        findsNothing,
      );
      await tester.enterText(find.byType(EditableText), 'garden');
      await tester.pumpAndSettle();
      expect(find.text('Bee Garden'), findsOneWidget);
      expect(find.text('Survival'), findsNothing);
      await plyCheckpoint('instance search');
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(find.text('Survival'), findsOneWidget);
      tester.view.physicalSize = const Size(800, 600);
      await tester.pumpAndSettle();
      await tap(tester, find.text('Survival'));
      await tester.ensureVisible(find.text('Vanilla Plus'));
      await tester.pumpAndSettle();
      expect(find.text('Vanilla Plus').hitTestable(), findsOneWidget);
      await plyCheckpoint('narrow inspector');
      await tap(tester, find.bySemanticsLabel(t.library.packs));
      expect(find.text(t.library.noPacksOrShaders), findsOneWidget);
      await tap(tester, find.bySemanticsLabel(t.common.screenshots));
      expect(find.text(t.gallery.noScreenshotsYet), findsOneWidget);
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(find.byTooltip(t.library.launchOptions), findsNothing);
    },
  );

  const testInstance = Instance(
    id: 'other',
    name: 'Workshop',
    version: '26.3',
    loader: 'Vanilla',
    memoryMb: 2048,
    archived: false,
    pinned: false,
    lastPlayed: 0,
  );
  for (final mode in ['full', 'reduced', 'off']) {
    testWidgets(
      'log workspace survives tab changes and follows inspector dismissal ($mode)',
      (tester) async {
        bridge.recovery = const [];
        bridge.instances = const [testInstance];
        bridge.history = SessionReport(
          text: [
            for (var i = 0; i < 45; i++)
              '[14:06:42] [main/INFO]: Loaded region $i',
            '[14:06:43] [main/WARN]: World unavailable',
            '[14:06:44] [main/ERROR]: Cannot open world',
            'Caused by: java.io.IOException: Data not found',
            '    at loader.Main.open(Main.java:110)',
            '[14:06:45] [main/INFO]: Stopping server',
          ].join('\n'),
          culprit: 46,
          issues: const [],
          advice: '',
        );
        addTearDown(() {
          bridge.instances = [];
          bridge.recovery = null;
          bridge.history = _Bridge.emptyLog;
        });
        await open(tester, motion: mode);
        await tap(tester, find.text('Library'));
        await tap(tester, find.text('Workshop').hitTestable().first);
        await tap(tester, find.bySemanticsLabel(t.library.logs));
        expect(find.text(t.library.logErrors), findsOneWidget);
        await tester.tap(find.text(t.library.openLogs));
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 100));
        if (mode == 'full') {
          await plyCheckpoint('workspace sliding past inspector');
        }
        await tester.pumpAndSettle();
        final field = find.descendant(
          of: find.byType(SearchField),
          matching: find.byType(EditableText),
        );
        await tester.enterText(field, 'world');
        await tester.pumpAndSettle();
        expect(find.text('1/2'), findsOneWidget);
        await tester.sendKeyEvent(LogicalKeyboardKey.enter);
        await tester.pumpAndSettle();
        expect(find.text('2/2'), findsOneWidget);
        if (mode == 'full') await plyCheckpoint('log workspace');
        await tap(tester, find.bySemanticsLabel(t.library.worlds));
        expect(find.text('Valley'), findsOneWidget);
        expect(find.text('2/2'), findsOneWidget);
        await tap(tester, find.text(t.library.openWorlds));
        expect(find.text(t.worlds.backUp), findsOneWidget);
        if (mode == 'full') await plyCheckpoint('world workspace');
        await tap(tester, find.byTooltip(t.library.backToLibrary));
        expect(find.text(t.library.openWorlds), findsOneWidget);
        expect(find.byTooltip(t.library.listView), findsOneWidget);
        await tap(tester, find.bySemanticsLabel(t.common.screenshots));
        await tap(tester, find.text(t.library.openScreenshots));
        expect(find.text(t.common.openFolder), findsOneWidget);
        await tap(tester, find.byTooltip(t.common.close));
        expect(find.byTooltip(t.library.backToLibrary), findsNothing);
        expect(find.byTooltip(t.library.listView), findsOneWidget);
      },
    );
  }

  const oldMap = Instance(
    id: 'old',
    name: 'Old Map',
    version: '26.3',
    loader: 'Vanilla',
    memoryMb: 2048,
    archived: true,
    pinned: false,
    lastPlayed: 0,
  );

  testWidgets(
    'legacy archive conflicts retry and restore directly to the library',
    (tester) async {
      bridge.recovery = const [];
      bridge.instances = const [testInstance];
      bridge.legacyArchive = oldMap;
      bridge.archiveConflict = true;
      addTearDown(() {
        bridge.instances = [];
        bridge.recovery = null;
        bridge.legacyArchive = null;
        bridge.archiveConflict = false;
      });
      await open(tester);
      await tap(tester, find.text('Library'));
      await tap(tester, find.byTooltip(t.library.archived));
      expect(
        find.text(t.library.archiveBlocked(names: oldMap.name)),
        findsOneWidget,
      );
      expect(find.text(oldMap.name), findsNothing);
      await tap(tester, find.byTooltip(t.common.close));
      await tap(tester, find.byTooltip(t.common.allInstances));
      bridge.archiveConflict = false;
      await tap(tester, find.byTooltip(t.library.archived));
      expect(find.text(oldMap.name), findsOneWidget);
      await tap(tester, find.byTooltip(t.common.restore));
      expect(find.text(oldMap.name), findsOneWidget);
      expect(find.text(testInstance.name), findsOneWidget);
      expect(bridge.instances.last.archived, isFalse);
    },
  );

  testWidgets('an independent world blocks deletion without a destination', (
    tester,
  ) async {
    bridge.recovery = const [];
    bridge.instances = const [oldMap];
    addTearDown(() {
      bridge.instances = [];
      bridge.recovery = null;
    });
    await open(tester);
    await tap(tester, find.text('Library'));
    await tap(tester, find.byTooltip(t.library.archived));
    await tester.tap(find.text(oldMap.name), buttons: kSecondaryMouseButton);
    await tester.pumpAndSettle();
    await tap(tester, find.text(t.library.deletePermanently));
    expect(find.text(t.library.needDestination), findsOneWidget);
    expect(bridge.instances.single, oldMap);
  });

  testWidgets(
    'instance context actions and permanent deletion with world review',
    (tester) async {
      bridge.recovery = const [];
      bridge.instances = const [testInstance];
      bridge.legacyArchive = oldMap;
      addTearDown(() {
        bridge.instances = [];
        bridge.recovery = null;
        bridge.legacyArchive = null;
        bridge.openedFolder = null;
      });
      await open(tester);
      await tap(tester, find.text('Library'));
      Future<void> menu(String label) async {
        await tester.tap(
          find.text(label).hitTestable().first,
          buttons: kSecondaryMouseButton,
        );
        await tester.pumpAndSettle();
      }

      await menu('Workshop');
      await plyCheckpoint('instance quick actions');
      await tap(tester, find.text(t.library.pinToHome));
      expect(bridge.instances.first.pinned, isTrue);
      await menu('Workshop');
      expect(find.text(t.library.unpinFromHome), findsOneWidget);
      await tap(tester, find.text(t.common.openFolder));
      expect(bridge.openedFolder, 'other');
      await tap(tester, find.byTooltip(t.library.archived));
      await menu('Old Map');
      await tap(tester, find.text(t.library.deletePermanently));
      await tap(tester, find.text(t.library.reviewRecovery));
      expect(find.text('Island'), findsOneWidget);
      expect(find.text(t.library.deleteNotice), findsOneWidget);
      await plyCheckpoint('private worlds');
      await tap(tester, find.text(t.library.deletePermanently));
      expect(find.text('Private'), findsOneWidget);
      await tap(tester, find.text(t.common.cancel));
      expect(bridge.instances.last, oldMap);
      await menu('Old Map');
      await tap(tester, find.text(t.library.deletePermanently));
      await tap(tester, find.text(t.library.reviewRecovery));
      await tap(tester, find.text('Private'));
      await tap(tester, find.text(t.library.deletePermanently));
      expect(find.text('Old Map'), findsNothing);
      expect(find.text(t.library.noArchivedInstances), findsOneWidget);
      await tap(tester, find.byTooltip(t.common.allInstances));
      expect(find.text('Workshop'), findsOneWidget);
      await tap(tester, find.byTooltip(t.library.archived));
      expect(find.text(t.library.noArchivedInstances), findsOneWidget);
    },
  );

  testWidgets('continue world cancels safely and ignores a double click', (
    tester,
  ) async {
    bridge.instances = const [
      Instance(
        id: 'owner',
        name: 'Survival',
        version: '26.3',
        loader: 'Vanilla',
        archived: false,
        pinned: false,
        memoryMb: 2048,
        lastPlayed: 1,
      ),
    ];
    bridge.recovery = const [];
    bridge.continuation = const ContinueTarget(
      instanceId: 'owner',
      worldId: 'physical-world-id',
      worldName: 'Valley',
    );
    bridge.worldTarget = const WorldTarget(
      instanceId: 'owner',
      worldId: 'Valley',
      folder: 'Valley',
      direct: false,
      requiresCopy: false,
      menuOnly: true,
    );
    final revalidated = bridge.pendingRevalidate = Completer<ContinueTarget>();
    final revalidations = bridge.revalidateCalls;
    final launches = bridge.launchCalls;
    addTearDown(() {
      bridge.instances = [];
      bridge.recovery = null;
      bridge.continuation = null;
      bridge.worldTarget = null;
      bridge.pendingRevalidate = null;
    });
    await open(tester);
    await tester.tap(find.text('Continue Valley'));
    await tester.tap(find.text('Continue Valley'));
    await tester.pump();
    expect(bridge.revalidateCalls, revalidations + 1);
    revalidated.complete(bridge.continuation!);
    await tester.pumpAndSettle();
    expect(find.text(t.resources.confirmOpenGame), findsOneWidget);
    await tap(tester, find.text(t.common.cancel));
    expect(bridge.launchCalls, launches);
  });

  testWidgets('drawer, account change and page change expire continue work', (
    tester,
  ) async {
    bridge.instances = const [
      Instance(
        id: 'owner',
        name: 'Survival',
        version: '26.3',
        loader: 'Vanilla',
        archived: false,
        pinned: false,
        memoryMb: 2048,
        lastPlayed: 1,
      ),
    ];
    bridge.recovery = const [];
    bridge.continuation = const ContinueTarget(
      instanceId: 'owner',
      serverId: 'server',
      serverName: 'Favorite Server',
      address: 'play.example.test',
      accountId: 'local',
    );
    final revalidated = bridge.pendingRevalidate = Completer<ContinueTarget>();
    final launches = bridge.launchCalls;
    final resolutions = bridge.worldCalls;
    addTearDown(() {
      bridge.instances = [];
      bridge.recovery = null;
      bridge.continuation = null;
      bridge.pendingRevalidate = null;
      bridge.profiles = const [
        Profile(id: 'local', name: 'Alex', selected: true, local: true),
        Profile(
          id: '00000000000000000000000000000000',
          name: 'Steve',
          selected: false,
          local: false,
        ),
      ];
    });
    await open(tester);
    expect(find.text('Join Favorite Server'), findsOneWidget);
    await plyCheckpoint('join server');
    await tester.tap(find.text('Join Favorite Server'));
    await tester.pump();
    await tap(tester, find.byTooltip('Accounts'));
    await tap(tester, find.text('Steve'));
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    await tap(tester, find.text('Library'));
    revalidated.complete(bridge.continuation!);
    await tester.pumpAndSettle();
    expect(bridge.launchCalls, launches);
    expect(bridge.worldCalls, resolutions);
  });

  testWidgets('startup recovery and dismissible errors are independent', (
    tester,
  ) async {
    await open(tester, failure: 'games');
    await tap(tester, find.byTooltip('Accounts'));
    await signIn(tester, 'Login failed');
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.text('Login failed'), findsOneWidget);
    await tap(tester, find.byTooltip('Close'));
    expect(find.text('Login failed'), findsNothing);
    expect(find.text('games unavailable'), findsOneWidget);
    await tap(tester, find.byTooltip('Accounts'));
    await signIn(tester, 'Login failed again');
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    bridge.failure = null;
    await tap(tester, find.text('Retry'));
    expect(find.text('New Instance'), findsOneWidget);
    expect(find.text('Login failed again'), findsOneWidget);
  });

  testWidgets('new instance enters through the real dialog transition', (
    tester,
  ) async {
    await open(tester);
    await tester.tap(find.text('New Instance'));
    await tester.pump();
    await tester.pump();
    expect(find.byType(CreationSheet), findsOneWidget);
    await tester.pump(const Duration(milliseconds: 16));
    final fade = tester.widget<LiquidGlassFade>(
      find.ancestor(
        of: find.byType(CreationSheet),
        matching: find.byType(LiquidGlassFade),
      ),
    );
    expect(fade.opacity.value, greaterThan(0));
    expect(fade.opacity.value, lessThan(1));
    final scales = tester
        .widgetList<Transform>(
          find.ancestor(
            of: find.byType(CreationSheet),
            matching: find.byType(Transform),
          ),
        )
        .map((transform) => transform.transform.entry(0, 0));
    expect(scales, contains(allOf(greaterThan(1), lessThan(1.2))));
    await tester.pumpAndSettle();
    expect(find.text('Custom'), findsOneWidget);
  });

  testWidgets('repeated entry before the first frame opens just one wizard', (
    tester,
  ) async {
    await open(tester);
    await tester.tap(find.text('New Instance'));
    await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyN);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
    await tester.pumpAndSettle();
    expect(find.byType(CreationSheet, skipOffstage: false), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.byType(CreationSheet, skipOffstage: false), findsNothing);
    await tap(tester, find.text('New Instance'));
    expect(find.byType(CreationSheet, skipOffstage: false), findsOneWidget);
  });

  testWidgets('new instance motion starts after a blocked preparation frame', (
    tester,
  ) async {
    await open(tester);
    await tester.tap(find.text('New Instance'));
    // Model a cold first build that spans far beyond the 404 ms route motion.
    await tester.pump(const Duration(seconds: 2));
    await tester.pump();
    expect(find.byType(CreationSheet), findsOneWidget);
    await tester.pump(const Duration(milliseconds: 16));
    final fade = tester.widget<LiquidGlassFade>(
      find.ancestor(
        of: find.byType(CreationSheet),
        matching: find.byType(LiquidGlassFade),
      ),
    );
    expect(fade.opacity.value, greaterThan(0));
    expect(fade.opacity.value, lessThan(1));
    await tester.pump(const Duration(milliseconds: 388));
    expect(fade.opacity.value, 1);
  });

  testWidgets('only sign-in cancellation is silent', (tester) async {
    await open(tester);
    await tap(tester, find.byTooltip('Accounts'));
    for (final message in ['Sign-in cancelled', 'Sign-in cancelled.']) {
      await signIn(tester, message);
      expect(find.text(message), findsNothing);
      expect(find.text('Add account'), findsOneWidget);
    }
    await signIn(tester, 'Sign-in cancelled by server');
    expect(find.text('Sign-in cancelled by server'), findsOneWidget);
  });

  testWidgets('offline skin read errors surface, online artwork falls back', (
    tester,
  ) async {
    await open(tester, failure: 'skin');
    await tap(tester, find.byTooltip('Accounts'));
    expect(find.text('skin unavailable'), findsOneWidget);
    expect(find.text('Artwork unavailable'), findsNothing);
    final status = await const AssetImage('assets/skins/slim/alex.png')
        .obtainCacheStatus(configuration: ImageConfiguration.empty);
    expect(status?.tracked, isTrue);
  });

  testWidgets(
    'a cold unconfirmed client cannot receive keyboard or menu control before positive recheck',
    (tester) async {
      bridge.instances = [
        const Instance(
          id: 'client',
          name: 'Recovery',
          version: '26.3',
          loader: 'Vanilla',
          archived: false,
          pinned: false,
          memoryMb: 2048,
          lastPlayed: 0,
        ),
      ];
      bridge.recovery = const [
        SessionProbe(
          id: 'client',
          ownership: SessionOwnership.unconfirmed,
          settlement: SessionSettlement.pending,
        ),
      ];
      final windowCalls = <MethodCall>[];
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        const MethodChannel('dev.krlite.dimensions/game-window'),
        (call) async {
          windowCalls.add(call);
          return true;
        },
      );
      addTearDown(() {
        bridge.recovery = null;
        bridge.instances = [];
      });
      await open(tester);
      await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
      await tester.pumpAndSettle();
      expect(windowCalls, isEmpty);
      await tap(tester, find.byTooltip('Downloads'));
      expect(find.text('Check again'), findsOneWidget);
      expect(find.text(t.transfers.requestQuitGame), findsNothing);
      final pending = bridge.pendingProbe = Completer<List<SessionProbe>>();
      final initial = bridge.probeCount;
      await tester.tap(find.text('Check again'));
      await tester.pump();
      await tester.tap(find.text('Check again'));
      await tester.pump(const Duration(seconds: 5));
      expect(bridge.probeCount, initial + 1);
      bridge.pendingProbe = null;
      pending.completeError('Temporary connection loss');
      await tester.pumpAndSettle();
      expect(find.text('Check again'), findsOneWidget);
      bridge.recovery = const [
        SessionProbe(
          id: 'client',
          attempt: 'a',
          pid: 31,
          started: 155,
          demo: false,
          ownership: SessionOwnership.owned,
          settlement: SessionSettlement.pending,
        ),
      ];
      await tap(tester, find.text('Check again'));
      expect(find.text(t.transfers.showGame), findsOneWidget);
      bridge.recovery = const [];
      await tap(tester, find.text(t.transfers.showGame));
      expect(windowCalls, isEmpty);
      expect(find.text('Check again'), findsOneWidget);
      bridge.recovery = const [
        SessionProbe(
          id: 'client',
          attempt: 'a',
          ownership: SessionOwnership.ended,
          settlement: SessionSettlement.pending,
        ),
      ];
      await tap(tester, find.text('Check again'));
      expect(find.text('Saving session results'), findsWidgets);
      bridge.recovery = const [
        SessionProbe(
          id: 'client',
          attempt: 'a',
          ownership: SessionOwnership.ended,
          settlement: SessionSettlement.settled,
        ),
      ];
      await tap(tester, find.text('Check again'));
      expect(find.text('Check again'), findsNothing);
      expect(windowCalls, isEmpty);
    },
  );

  for (final consent in [false, true]) {
    testWidgets(
      'offline file prompt preserves the branch and account: consent=$consent',
      (tester) async {
        bridge.instances = const [
          Instance(
            id: 'branch',
            name: 'Test branch',
            version: '1.21.11',
            loader: 'Vanilla',
            archived: false,
            pinned: false,
            memoryMb: 2048,
            lastPlayed: 0,
          ),
        ];
        bridge.recovery = const [];
        final original = bridge.requests.length;
        final first = bridge.launchEvents = StreamController<Progress>();
        addTearDown(() {
          bridge.instances = [];
          bridge.recovery = null;
          bridge.launchEvents = null;
        });
        await open(tester);
        await tap(tester, find.text('Library'));
        await tap(tester, find.text('Test branch').hitTestable().first);
        await tap(tester, find.byTooltip(t.library.launchOptions));
        await tester.tap(find.text(t.library.playOffline));
        await tester.pump();
        first.add(
          const Progress(
            stage: Stage.missingFiles,
            verified: 0,
            total: 0,
            pid: 0,
            remaining: 0,
            speed: 0,
          ),
        );
        unawaited(first.close());
        await tester.pumpAndSettle();
        expect(find.text(t.sessions.missingFiles), findsWidgets);
        expect(find.text(t.sessions.repairOffline), findsOneWidget);
        expect(bridge.requests.skip(original), [
          (id: 'branch', account: 'local', offline: true, repair: false),
        ]);
        final cancel = find.text(t.common.cancel).hitTestable();
        final download = find.text(t.sessions.repairFiles).hitTestable();
        expect(download, findsOneWidget);
        expect(cancel, findsOneWidget);
        await plyCheckpoint('offline repair');
        if (!consent) {
          await tap(tester, cancel);
          expect(bridge.requests.length, original + 1);
          expect(find.text(t.sessions.repairFiles), findsNothing);
          return;
        }
        final second = bridge.launchEvents = StreamController<Progress>();
        await tester.tap(download);
        await tester.pump();
        expect(bridge.requests.last, (
          id: 'branch',
          account: 'local',
          offline: true,
          repair: true,
        ));
        second.add(
          const Progress(
            stage: Stage.running,
            attempt: 'repaired',
            verified: 0,
            total: 0,
            pid: 10,
            remaining: 0,
            speed: 0,
          ),
        );
        await tester.pumpAndSettle();
        expect(find.text(t.sessions.running), findsWidgets);
        expect(find.text(t.sessions.repairFiles), findsNothing);
        expect(bridge.requests.length, original + 2);
        unawaited(second.close());
        await tester.pumpAndSettle();
      },
    );
  }

  if (const bool.fromEnvironment('DIMENSIONS_GAME_NAVIGATION')) {
    testWidgets('only the bound game can return to its library tab', (
      tester,
    ) async {
      const channel = MethodChannel('dev.krlite.dimensions/game-window');
      final messenger = tester.binding.defaultBinaryMessenger;
      final calls = <MethodCall>[];
      messenger.setMockMethodCallHandler(channel, (call) async {
        calls.add(call);
        if (call.method == 'prepareNavigation') {
          return {'attempt': 'ticket', 'nonce': 'test', 'port': 1234};
        }
        return true;
      });
      bridge.instances = [
        const Instance(
          id: 'client',
          name: 'Test Fabric',
          gameNavigation: true,
          version: '1.21.11',
          loader: 'Fabric',
          loaderVersion: '0.20.1',
          archived: false,
          pinned: false,
          memoryMb: 2048,
          lastPlayed: 0,
        ),
      ];
      bridge.recovery = const [];
      final stream = bridge.launchEvents = StreamController<Progress>();
      addTearDown(() {
        bridge.instances = [];
        bridge.recovery = null;
        bridge.launchEvents = null;
      });
      await open(tester);
      await tap(tester, find.text('Library'));
      await tap(tester, find.text('Test Fabric').hitTestable().first);
      await tap(tester, find.byTooltip(t.library.launchOptions));
      await tester.tap(find.text(t.library.playOffline));
      await tester.pump();
      stream.add(
        const Progress(
          stage: Stage.running,
          attempt: 'new',
          pid: 38,
          verified: 0,
          total: 0,
          remaining: 0,
          speed: 0,
        ),
      );
      await tester.pumpAndSettle();
      expect(calls.last.arguments, {'attempt': 'ticket', 'pid': 38});
      for (final step in [
        ('background', t.sessions.background),
        ('disconnected', t.sessions.returnUnavailable),
        ('foreground', t.sessions.running),
      ]) {
        await messenger.handlePlatformMessage(
          channel.name,
          channel.codec.encodeMethodCall(
            MethodCall('navigationState', {
              'attempt': 'ticket',
              'pid': 38,
              'state': step.$1,
            }),
          ),
          null,
        );
        await tester.pumpAndSettle();
        expect(find.text(step.$2).hitTestable(), findsWidgets);
        await plyCheckpoint('navigation ${step.$1}');
      }
      for (final pid in [37, 38]) {
        await messenger.handlePlatformMessage(
          channel.name,
          channel.codec.encodeMethodCall(
            MethodCall('navigationReturn', {'attempt': 'ticket', 'pid': pid}),
          ),
          null,
        );
        await tester.pumpAndSettle();
        expect(
          find.byTooltip(t.library.launchOptions).hitTestable(),
          pid == 37 ? findsNothing : findsOneWidget,
        );
      }
      unawaited(stream.close());
      await tester.pumpAndSettle();
      expect(calls.last.method, 'endNavigation');
    });
  }

  testWidgets(
    'returning from a running game restores instance query and search focus',
    (tester) async {
      bridge.instances = [
        const Instance(
          id: 'client',
          name: 'Recovery',
          version: '26.3',
          loader: 'Vanilla',
          archived: false,
          pinned: false,
          memoryMb: 2048,
          lastPlayed: 0,
        ),
      ];
      bridge.recovery = const [];
      final stream = bridge.launchEvents = StreamController<Progress>();
      addTearDown(() {
        bridge.instances = [];
        bridge.recovery = null;
        bridge.launchEvents = null;
      });
      await open(tester);
      await tap(tester, find.text('Library'));
      await tap(tester, find.text('Recovery').hitTestable().first);
      await tap(tester, find.byTooltip(t.library.searchInstances));
      final search = find.descendant(
        of: find.byType(SearchField),
        matching: find.byType(EditableText),
      );
      await tester.enterText(search, 'Rec');
      await tester.pumpAndSettle();
      final focus = tester.widget<EditableText>(search).focusNode;
      expect(focus.hasFocus, isTrue);
      await tap(tester, find.byTooltip(t.library.launchOptions));
      await tester.tap(find.text(t.library.playOffline));
      await tester.pump();
      stream.add(
        const Progress(
          stage: Stage.running,
          attempt: 'single',
          pid: 10,
          verified: 0,
          total: 0,
          remaining: 0,
          speed: 0,
        ),
      );
      await tester.pumpAndSettle();
      expect(focus.hasFocus, isFalse);
      await plyCheckpoint('active game');
      unawaited(stream.close());
      await tester.pumpAndSettle();
      expect(tester.widget<EditableText>(search).controller.text, 'Rec');
      expect(focus.hasFocus, isTrue);
    },
  );

  testWidgets('normal exit stays in the picker until every write finishes', (
    tester,
  ) async {
    await open(tester);
    await tap(tester, find.byTooltip('Accounts'));
    await tap(tester, find.byTooltip('Change skin'));
    await tap(tester, find.text('Ari'));
    expect(pendingWrites.busy, isFalse);
    final first = bridge.pendingSkin = Completer<OfflineSkin>();
    addTearDown(() => bridge.pendingSkin = null);
    await tester.tap(find.text('Save'));
    await tester.pump();
    expect(pendingWrites.busy, isTrue);
    final other = Completer<void>();
    final writing = pendingWrites.run(() => other.future);
    final exit1 = tester.binding.handleRequestAppExit();
    final exit2 = tester.binding.handleRequestAppExit();
    await tester.pump(const Duration(milliseconds: 500));
    expect(find.text('Saving changes'), findsOneWidget);
    await tester.tap(find.text('OK'));
    await tester.pumpAndSettle();
    expect(await exit1, AppExitResponse.cancel);
    expect(await exit2, AppExitResponse.cancel);
    first.completeError('save unavailable');
    await tester.pumpAndSettle();
    expect(pendingWrites.busy, isTrue);
    expect(find.text('save unavailable'), findsOneWidget);
    expect(find.text('Save'), findsOneWidget);
    other.complete();
    await writing;
    expect(pendingWrites.busy, isFalse);
    bridge.pendingSkin = null;
    await tap(tester, find.text('Save'));
    expect(find.text('save unavailable'), findsNothing);
    expect(find.byTooltip('Change skin'), findsOneWidget);
    expect(await tester.binding.handleRequestAppExit(), AppExitResponse.exit);
  });

  testWidgets('local skin and cover actions share a picture glyph', (
    tester,
  ) async {
    bridge.instances = [
      const Instance(
        id: 'sample',
        name: 'Sample',
        version: '26.3',
        loader: 'Vanilla',
        archived: false,
        pinned: false,
        memoryMb: 2048,
        lastPlayed: 0,
      ),
    ];
    addTearDown(() => bridge.instances = []);
    await open(tester);
    await tap(tester, find.text('Library'));
    await tap(tester, find.text('Sample').hitTestable().first);
    for (final label in ['Choose Image…', 'Choose PNG…']) {
      if (label == 'Choose PNG…') {
        await tap(tester, find.byTooltip('Accounts'));
        await tap(tester, find.byTooltip('Change skin'));
      }
      final button = find.ancestor(
        of: find.text(label),
        matching: label == 'Choose Image…'
            ? find.byType(ListRow)
            : find.byType(TextButton),
      );
      final icon = tester.widget<GlyphIcon>(
        find.descendant(of: button, matching: find.byType(GlyphIcon)),
      );
      expect(icon.glyph, Tabler.photo);
      expect(icon.size, 18);
    }
  });

  testWidgets('a failed skin save leaves the picker usable for retry', (
    tester,
  ) async {
    await open(tester, failure: 'save');
    await tap(tester, find.byTooltip('Accounts'));
    await tap(tester, find.byTooltip('Change skin'));
    await tap(tester, find.text('Ari'));
    await tap(tester, find.text('Save'));
    expect(find.text('save unavailable'), findsOneWidget);
    bridge.failure = null;
    await tap(tester, find.text('Save'));
    expect(find.text('save unavailable'), findsNothing);
    expect(find.byTooltip('Change skin'), findsOneWidget);
    expect(find.text('Save'), findsNothing);
  });
}
