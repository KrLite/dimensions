import 'dart:async';

import 'package:dimensions/main.dart' show Workspace;
import 'package:dimensions/motion.dart';
import 'package:dimensions/src/rust/api.dart';
import 'package:dimensions/src/rust/frb_generated.dart';
import 'package:dimensions/strings.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:prism_ui/prism_ui.dart';

import 'ply_checkpoint.dart';

class _Bridge extends Fake implements RustLibApi {
  bool? navigation = false;
  String? failure;
  Completer<void>? pending;
  final changes = <bool>[];

  Instance get row => Instance(
    id: 'survival',
    name: 'Survival',
    version: navigation == null ? '1.21.10' : '1.21.11',
    loader: 'Fabric',
    loaderVersion: navigation == null ? '0.19.0' : '0.20.1',
    archived: false,
    pinned: false,
    memoryMb: 2048,
    lastPlayed: 0,
    gameNavigation: navigation,
  );

  void reset({bool? value = false}) {
    navigation = value;
    failure = null;
    pending = null;
    changes.clear();
  }

  @override
  Future<AppSettings> crateApiSettingsGet({required bool preview}) async =>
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
      );

  @override
  Future<List<SessionProbe>> crateApiSessionProbes({
    required bool preview,
    required List<TrackedSession> tracked,
  }) async => const [];

  @override
  Future<void> crateApiRecoverBranches({required bool preview}) async {}

  @override
  Future<List<Instance>> crateApiListInstances({required bool preview}) async =>
      [row];

  @override
  Future<List<Profile>> crateApiAccountsList({required bool preview}) async =>
      const [];

  @override
  Future<bool> crateApiMirrorEnabled({required bool preview}) async => false;

  @override
  Future<ContinueTarget?> crateApiContinueTarget({
    required bool preview,
  }) async => null;

  @override
  Future<List<String>> crateApiPanorama({
    required bool preview,
    required String version,
  }) async => const [];

  @override
  Future<List<String>> crateApiInstanceGroups({required bool preview}) async =>
      const [];

  @override
  Future<List<InstanceLayout>> crateApiInstanceLayouts({
    required bool preview,
  }) async => const [
    InstanceLayout(id: 'survival', icon: 'grass', group: '', template: false),
  ];

  @override
  Future<void> crateApiSetInstanceGameNavigation({
    required bool preview,
    required String id,
    required bool enabled,
  }) async {
    changes.add(enabled);
    if (failure case final message?) throw message;
    if (pending case final operation?) await operation.future;
    navigation = enabled;
  }
}

void main() {
  final bridge = _Bridge();

  setUpAll(() => RustLib.initMock(api: bridge));
  tearDownAll(RustLib.dispose);
  setUp(() => bridge.reset());

  Future<Finder> openEditor(WidgetTester tester) async {
    await tester.binding.setSurfaceSize(const Size(1200, 800));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      const MethodChannel('dev.krlite.dimensions/icon'),
      (_) async => true,
    );
    await tester.pumpWidget(
      PrismApp(
        localizationsDelegates: const [PrismStrings()],
        builder: (context, child) => Motion(
          reduced: false,
          child: ViewScope(
            size: MediaQuery.sizeOf(context),
            isMobile: false,
            child: child!,
          ),
        ),
        liquidGlass: LiquidGlassQuality.standard,
        home: const Workspace(),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Library'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Survival').hitTestable().first);
    await tester.pumpAndSettle();
    final toggle = find.byKey(const ValueKey(('game-navigation', 'survival')));
    if (const bool.fromEnvironment('DIMENSIONS_GAME_NAVIGATION')) {
      await tester.ensureVisible(toggle);
    }
    await tester.pumpAndSettle();
    return toggle;
  }

  if (!const bool.fromEnvironment('DIMENSIONS_GAME_NAVIGATION')) {
    testWidgets('normal builds do not offer the experimental setting', (
      tester,
    ) async {
      expect(await openEditor(tester), findsNothing);
      expect(find.text(t.library.maximumMemory), findsOneWidget);
    });
    return;
  }

  testWidgets('instance navigation enables, disables, and ignores repeats', (
    tester,
  ) async {
    final toggle = await openEditor(tester);
    expect(tester.widget<Switch>(toggle).value, isFalse);

    bridge.pending = Completer<void>();
    await tester.tap(toggle);
    await tester.tap(toggle);
    await tester.pump();
    expect(bridge.changes, [true]);
    expect(tester.widget<Switch>(toggle).onChanged, isNull);

    bridge.pending!.complete();
    await tester.pumpAndSettle();
    expect(tester.widget<Switch>(toggle).value, isTrue);
    await plyCheckpoint('game navigation enabled');

    bridge.pending = null;
    await tester.tap(toggle);
    await tester.pumpAndSettle();
    expect(bridge.changes, [true, false]);
    expect(tester.widget<Switch>(toggle).value, isFalse);
  });

  testWidgets('failed instance navigation save keeps the previous value', (
    tester,
  ) async {
    bridge.failure = 'Navigation save unavailable';
    final toggle = await openEditor(tester);

    await tester.tap(toggle);
    await tester.pumpAndSettle();

    expect(bridge.changes, [true]);
    expect(find.text('Navigation save unavailable'), findsOneWidget);
    expect(tester.widget<Switch>(toggle).value, isFalse);
    expect(tester.widget<Switch>(toggle).onChanged, isNotNull);
  });

  testWidgets('incompatible instance explains that navigation is unavailable', (
    tester,
  ) async {
    bridge.reset(value: null);
    final toggle = await openEditor(tester);

    expect(find.text(t.library.gameNavigationUnavailable), findsOneWidget);
    expect(find.text(t.library.gameNavigationRequirements), findsOneWidget);
    await plyCheckpoint('game navigation incompatible');
    expect(tester.widget<Switch>(toggle).value, isFalse);
    expect(tester.widget<Switch>(toggle).onChanged, isNull);
    await tester.tap(toggle);
    expect(bridge.changes, isEmpty);
  });
}
