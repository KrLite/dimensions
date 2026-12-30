import 'package:dimensions/main.dart' show Workspace;
import 'package:dimensions/motion.dart';
import 'package:dimensions/src/rust/api.dart';
import 'package:dimensions/src/rust/frb_generated.dart';
import 'package:dimensions/strings.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:prism_ui/prism_ui.dart';

import 'ply_checkpoint.dart';

class _Catalog extends Fake implements RustLibApi {
  final instances = [
    for (final name in ['Forest', 'Desert'])
      Instance(
        id: name,
        name: name,
        version: '1.21',
        loader: 'Vanilla',
        archived: false,
        pinned: false,
        memoryMb: 2048,
        lastPlayed: 0,
      ),
  ];
  final worlds = [
    for (var i = 0; i < 40; i++)
      LibraryWorld(
        id: 'w$i',
        instanceId: i < 2 ? 'Forest' : 'Desert',
        name: 'Valley $i',
        folder: 'save-$i',
        independent: false,
        modified: 0,
      ),
  ];
  final servers = [
    const LibraryServer(
      id: 'a',
      name: 'Orchard',
      address: 'a.test',
      instanceId: 'Forest',
      sources: [],
    ),
    const LibraryServer(
      id: 'b',
      name: 'Dunes',
      address: 'b.test',
      sources: ['Desert'],
    ),
    const LibraryServer(
      id: 'c',
      name: 'Shared',
      address: 'c.test',
      sources: ['Forest', 'Desert'],
    ),
  ];
  String? error;
  int scans = 0;

  @override
  Future<ResourceLibrary> crateApiResourceLibrary({
    required bool preview,
  }) async {
    if (error case final failure?) throw failure;
    return ResourceLibrary(
      instances: instances,
      worlds: worlds,
      servers: servers,
    );
  }

  @override
  Future<void> crateApiRefreshLibraryWorlds({required bool preview}) async {
    scans++;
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
        motion: 'full',
        memoryMb: 2048,
        javaRuntimes: [],
        games: '',
      );

  @override
  Future<List<SessionProbe>> crateApiSessionProbes({
    required bool preview,
    required List<TrackedSession> tracked,
  }) async => [];

  @override
  Future<void> crateApiRecoverBranches({required bool preview}) async {}

  @override
  Future<List<Instance>> crateApiListInstances({required bool preview}) async =>
      instances;

  @override
  Future<List<Profile>> crateApiAccountsList({required bool preview}) async =>
      [];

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
  }) async => [];

  @override
  Future<List<InstanceLayout>> crateApiInstanceLayouts({
    required bool preview,
  }) async => [];

  @override
  Future<List<String>> crateApiInstanceGroups({required bool preview}) async =>
      [];
}

void main() {
  late _Catalog api;
  setUp(() {
    api = _Catalog();
    RustLib.initMock(api: api);
  });
  tearDown(RustLib.dispose);

  Future<void> tap(WidgetTester tester, Finder target) async {
    await tester.tap(target);
    await tester.pumpAndSettle();
  }

  Future<void> menu(WidgetTester tester, String name) async {
    await tester.tap(
      find.text(name),
      kind: PointerDeviceKind.mouse,
      buttons: kSecondaryMouseButton,
    );
    await tester.pumpAndSettle();
  }

  Future<void> open(WidgetTester tester, String section) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(1240, 780);
    addTearDown(() {
      tester.view.resetPhysicalSize();
      tester.view.resetDevicePixelRatio();
    });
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
    await tap(tester, find.text('Library'));
    await tap(tester, find.text(section));
  }

  testWidgets('worlds keep a live paired list beside the inspector', (
    tester,
  ) async {
    await open(tester, t.resources.worlds);
    Offset at(String text) => tester.getCenter(find.text(text));
    expect(at('Valley 0').dy, at('Valley 1').dy);
    expect(at('Desert').dy, greaterThan(at('Forest').dy));
    expect(find.text(t.resources.storedIn), findsNothing);
    await tap(tester, find.byTooltip(t.library.listView));
    expect(at('Forest').dy, at('Desert').dy);
    expect(at('Desert').dx, greaterThan(at('Forest').dx));
    await tap(tester, find.text('Forest'));
    expect(find.text('Valley 0'), findsNothing);
    expect(find.text('Valley 2'), findsOneWidget);
    await tap(tester, find.text('Forest'));
    await menu(tester, 'Valley 0');
    expect(find.text(t.resources.openWith), findsOneWidget);
    expect(find.text(t.resources.backUpTo), findsOneWidget);
    await tap(tester, find.text(t.common.details));
    expect(at(t.resources.storedIn).dx, lessThan(at('Valley 1').dx));
    await tap(tester, find.text('Valley 1'));
    await plyCheckpoint('world inspector');
    expect(find.text('Valley 1').hitTestable(), findsNWidgets(2));
    final top = at('Desert').dy;
    await tester.drag(find.text('Valley 5'), const Offset(0, -320));
    await tester.pumpAndSettle();
    expect(at('Desert').dy, top);
    expect(find.text('Valley 2').hitTestable(), findsNothing);
    await tap(tester, find.text('Desert'));
    expect(find.text('Valley 2'), findsNothing);
    expect(find.text(t.resources.storedIn), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.text(t.resources.storedIn), findsNothing);
    await tap(tester, find.text('Desert'));
    await tester.drag(find.text('Valley 5'), const Offset(0, -320));
    await tester.pumpAndSettle();
    final before = at('Valley 9').dy;
    await tap(tester, find.text(t.resources.servers));
    await tap(tester, find.text(t.resources.worlds));
    expect(at('Valley 9').dy, closeTo(before, 1));
    await tap(tester, find.byTooltip(t.common.refresh));
    expect(api.scans, 1);
    await tap(tester, find.text(t.resources.servers));
    expect(find.byTooltip(t.library.gridView), findsOneWidget);
    expect(at('Forest').dy, at('Desert').dy);
  });

  testWidgets(
    'servers filter every source without duplicating shared entries',
    (tester) async {
      await open(tester, t.resources.servers);
      expect(find.text('Shared'), findsOneWidget);
      expect(find.text(t.resources.chooseOnJoin), findsOneWidget);
      await tap(tester, find.text('Desert'));
      expect(find.text('Dunes'), findsNothing);
      expect(find.text('Orchard'), findsOneWidget);
      await tap(tester, find.text('Desert'));
      await tap(tester, find.byTooltip(t.common.allInstances));
      await tap(
        tester,
        find.descendant(
          of: find.byType(PopupMenu),
          matching: find.text('Desert'),
        ),
      );
      expect(find.text('Orchard'), findsNothing);
      expect(find.text('Shared'), findsOneWidget);
      await menu(tester, 'Shared');
      expect(find.text(t.resources.joinWith), findsOneWidget);
      expect(find.text(t.resources.edit), findsOneWidget);
      await tap(tester, find.text(t.common.remove));
      expect(find.text(t.resources.removeServerNotice), findsOneWidget);
      await tap(tester, find.text(t.common.cancel));
      await tap(tester, find.text('Shared'));
      expect(find.text(t.resources.foundIn), findsOneWidget);
      await plyCheckpoint('server inspector');
      expect(find.text('Dunes').hitTestable(), findsOneWidget);
      await tap(tester, find.byTooltip(t.common.close));
      await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.keyF);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(EditableText), 'Forest c.test');
      await tester.pumpAndSettle();
      expect(find.text('Shared'), findsOneWidget);
      expect(find.text('Dunes'), findsNothing);
      await tester.enterText(find.byType(EditableText), 'missing');
      await tester.pumpAndSettle();
      expect(find.text(t.resources.noMatches), findsOneWidget);
    },
  );

  testWidgets('retry and refresh keep empty catalog actions available', (
    tester,
  ) async {
    api.error = 'Unavailable catalog';
    api.servers.clear();
    api.worlds.clear();
    await open(tester, t.resources.servers);
    expect(find.text(api.error!), findsOneWidget);
    api.error = null;
    await tap(tester, find.text(t.common.retry));
    expect(find.text(t.resources.noServers), findsOneWidget);
    expect(find.text(t.resources.addServer).hitTestable(), findsOneWidget);
    await tap(tester, find.text(t.resources.worlds));
    expect(find.text(t.resources.noWorlds), findsOneWidget);
    api.error = 'Refresh failed';
    await tap(tester, find.byTooltip(t.common.refresh));
    expect(find.text(api.error!), findsOneWidget);
    expect(find.text(t.resources.restoreBackup).hitTestable(), findsOneWidget);
  });
}
