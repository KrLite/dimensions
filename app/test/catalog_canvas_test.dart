import 'package:dimensions/app_material.dart';
import 'package:dimensions/main.dart' show DimensionsApp, Workspace;
import 'package:dimensions/motion.dart';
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
  String motion = 'full';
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
      AppSettings(
        accent: 'purple',
        customHue: 261,
        appIcon: 'obsidian',
        darkAppIcon: 'obsidian',
        useDarkAppIcon: false,
        language: 'system',
        appearance: 'system',
        motion: motion,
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
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context)
              .copyWith(disableAnimations: api.motion != 'full'),
          child: Motion(
            reduced: api.motion == 'reduced',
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
    await tap(tester, find.text('Library'));
    await tap(tester, find.text(section));
  }

  for (final brightness in Brightness.values) {
    testWidgets(
      'material preview keeps the live library and menus in ${brightness.name}',
      (tester) async {
        api.motion = 'off';
        tester.view.devicePixelRatio = 1;
        tester.view.physicalSize = const Size(1080, 720);
        tester.platformDispatcher.platformBrightnessTestValue = brightness;
        addTearDown(() {
          tester.platformDispatcher.clearPlatformBrightnessTestValue();
          tester.view.resetPhysicalSize();
          tester.view.resetDevicePixelRatio();
        });
        await tester.pumpWidget(
          TranslationProvider(child: const DimensionsApp()),
        );
        await tester.pumpAndSettle();
        final workspace = tester.element(find.byType(Workspace));
        await tester.runAsync(
          () => precacheImage(
            const AssetImage('assets/icons/grass.png'),
            workspace,
          ),
        );

        Future<void> cycle() async {
          await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
          await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
          await tester.sendKeyDownEvent(LogicalKeyboardKey.keyM);
          await tester.sendKeyRepeatEvent(LogicalKeyboardKey.keyM);
          await tester.sendKeyUpEvent(LogicalKeyboardKey.keyM);
          await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
          await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
          await tester.pumpAndSettle();
        }

        Future<void> preview(String scene, void Function(bool) check) async {
          for (final style in AppMaterial.values) {
            final glass = style == AppMaterial.ultra;
            expect(AppMaterial.of(workspace), style);
            expect(LiquidGlassScope.of(workspace), glass);
            if (glass) {
              expect(
                LiquidGlassScope.qualityOf(workspace),
                LiquidGlassQuality.ultra,
              );
            } else {
              expect(find.byType(LiquidGlass), findsNothing);
              expect(find.byType(BackdropFilter), findsNothing);
            }
            check(glass);
            await plyCheckpoint('${style.name} $scene');
            await cycle();
          }
          expect(AppMaterial.of(workspace), AppMaterial.ultra);
        }

        await preview('home', (glass) {
          expect(
            find.byType(BackdropFilter),
            glass ? findsOneWidget : findsNothing,
          );
          expect(
            find.byTooltip(t.common.settings).hitTestable(),
            findsOneWidget,
          );
        });
        await tap(tester, find.text(t.navigation.instanceLibrary));
        await tap(tester, find.text('Forest'));
        final name = find.byWidgetPredicate(
          (w) => w is EditableText && w.controller.text == 'Forest',
        );
        await tester.enterText(name, 'Forest draft');
        await tester.pumpAndSettle();
        await tap(tester, find.byTooltip(t.library.importAction));
        await preview('inspector menu', (glass) {
          expect(find.text('Forest draft'), findsOneWidget);
          expect(
            find.text(t.library.chooseModpack).hitTestable(),
            findsOneWidget,
          );
          final card = tester.widget<PopupMenuCard>(find.byType(PopupMenuCard));
          expect(card.glass != null, glass);
          expect(
            find.descendant(
              of: find.byType(FloatingPane),
              matching: find.byType(LiquidGlass),
            ),
            glass ? findsNWidgets(2) : findsNothing,
          );
        });
        await tester.sendKeyEvent(LogicalKeyboardKey.escape);
        await tester.pumpAndSettle();
        await tap(tester, find.byTooltip(t.library.searchInstances));
        final search = find.descendant(
          of: find.byType(SearchField),
          matching: find.byType(EditableText),
        );
        await tester.enterText(search, 'For');
        await tester.pumpAndSettle();
        await preview('search', (glass) {
          expect(
            tester.widget<GooSurface>(find.byType(GooSurface)).glass != null,
            glass,
          );
          expect(
            tester.widget<EditableText>(search).focusNode.hasFocus,
            isTrue,
          );
          expect(find.text('For'), findsOneWidget);
          expect(find.text('Desert'), findsNothing);
        });
      },
      variant: TargetPlatformVariant.only(TargetPlatform.macOS),
    );
  }

  testWidgets('grid eases within a column count and wraps on resize', (
    tester,
  ) async {
    await open(tester, t.resources.worlds);
    double x() => tester.getCenter(find.text('Valley 1')).dx;
    double y() => tester.getCenter(find.text('Valley 11')).dy;
    final start = x();
    tester.view.physicalSize = const Size(1280, 780);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 45));
    final moving = x();
    await tester.pumpAndSettle();
    expect(moving, greaterThan(start));
    expect(moving, lessThan(x()));
    final top = y();
    tester.view.physicalSize = const Size(1050, 780);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 40));
    final wrapping = y();
    await plyCheckpoint('world grid wrapping');
    await tester.pumpAndSettle();
    expect(wrapping, greaterThan(top));
    expect(wrapping, lessThan(y()));
    tester.view.physicalSize = const Size(1280, 780);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 32));
    tester.view.physicalSize = const Size(1240, 780);
    await tester.pumpAndSettle();
    expect(x(), closeTo(start, .1));
    expect(y(), closeTo(top, .1));
  });

  testWidgets(
    'library keeps its switcher and pushes pages in both directions',
    (tester) async {
      await open(tester, t.resources.instances);
      final picker = find
          .ancestor(
            of: find.text(t.resources.worlds),
            matching: find.byWidgetPredicate(
              (widget) => widget is SegmentedControl,
            ),
          )
          .first;
      final state = tester.state(picker);
      final origin = tester.getCenter(find.text('Forest')).dx;
      Rect viewport(String text) => tester.getRect(
        find
            .ancestor(
              of: find.text(text),
              matching: find.byType(CustomScrollView),
            )
            .first,
      );
      final original = viewport('Forest');
      expect(original.bottom, tester.view.physicalSize.height);
      Future<void> midway(String label) async {
        await tester.tap(find.text(label));
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 120));
        expect(tester.state(picker), same(state));
      }

      await midway(t.resources.worlds);
      final entering = viewport('Valley 0');
      final leaving = viewport(t.library.ungrouped);
      expect(
        entering.left - leaving.left,
        closeTo(tester.view.physicalSize.width, .01),
      );
      expect(tester.getCenter(find.text('Forest').first).dx, lessThan(origin));
      expect(tester.getCenter(find.text('Valley 0')).dx, greaterThan(500));
      await plyCheckpoint('instances to worlds');
      await tester.pumpAndSettle();
      await midway(t.resources.servers);
      expect(tester.getCenter(find.text('Valley 0')).dx, lessThan(0));
      await midway(t.resources.worlds);
      await tester.pumpAndSettle();
      expect(find.text('Orchard'), findsNothing);
      await midway(t.resources.instances);
      expect(tester.getCenter(find.text('Valley 0')).dx, greaterThan(500));
      await tester.pumpAndSettle();
      expect(tester.getCenter(find.text('Forest')).dx, closeTo(origin, .1));
    },
  );

  for (final mode in ['reduced', 'off']) {
    testWidgets('library avoids spatial motion in $mode mode', (tester) async {
      api.motion = mode;
      await open(tester, t.resources.worlds);
      final world = find.text('Valley 0');
      tester.view.physicalSize = const Size(1280, 780);
      await tester.pump();
      final resized = tester.getCenter(world);
      await tester.pumpAndSettle();
      expect(tester.getCenter(world), resized);
      await tester.tap(find.text(t.resources.servers));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 50));
      if (mode == 'off') {
        expect(world, findsNothing);
      } else {
        expect(tester.getCenter(world), resized);
      }
      final server = tester.getCenter(find.text('Orchard'));
      await tester.pumpAndSettle();
      expect(tester.getCenter(find.text('Orchard')), server);
      expect(world, findsNothing);
    });
  }

  for (final mode in ['full', 'reduced', 'off']) {
    testWidgets(
      'world and server groups respond to repeated toggles in $mode',
      (tester) async {
        api.motion = mode;
        await open(tester, t.resources.worlds);
        for (final section in [t.resources.worlds, t.resources.servers]) {
          final worlds = section == t.resources.worlds;
          if (!worlds) await tap(tester, find.text(section));
          final heading = find.text('Forest');
          final row = find.text(worlds ? 'Valley 0' : 'Orchard');
          double next() => tester.getCenter(find.text('Desert')).dy;
          final expanded = next();
          final gap = expanded - tester.getCenter(row).dy;
          await tap(tester, heading);
          final collapsed = next();
          expect(collapsed, lessThan(expanded));
          await tester.tap(heading);
          await tester.pump();
          await tester.pump(const Duration(milliseconds: 55));
          expect(row, findsOneWidget);
          if (mode == 'full') {
            expect(next(), inExclusiveRange(collapsed, expanded));
            expect(next() - tester.getCenter(row).dy, closeTo(gap, .01));
            await plyCheckpoint(
              worlds ? 'world unfolding' : 'server unfolding',
            );
            await tester.tap(heading);
            await tester.pump();
            await tester.pump(const Duration(milliseconds: 50));
            await tester.tap(heading);
          } else {
            expect(next(), expanded);
          }
          await tester.pumpAndSettle();
          expect(next(), closeTo(expanded, .01));
          expect(row.hitTestable(), findsOneWidget);
        }
      },
    );
  }

  testWidgets('filters reflect the active source separately on each page', (
    tester,
  ) async {
    await open(tester, t.resources.worlds);
    double? fill() => tester
        .widget<GlyphIcon>(
          find.byWidgetPredicate(
            (w) => w is GlyphIcon && w.glyph == Tabler.filter,
          ),
        )
        .fill;
    Future<void> select(String current, String target) async {
      await tap(tester, find.byTooltip(current));
      await tap(
        tester,
        find.descendant(
          of: find.byType(PopupMenu),
          matching: find.text(target),
        ),
      );
    }

    for (final section in [t.resources.worlds, t.resources.servers]) {
      if (section == t.resources.servers) await tap(tester, find.text(section));
      expect(fill(), 0);
      await select(t.common.allInstances, 'Desert');
      expect(fill(), 1);
      for (final label in [t.library.listView, t.library.gridView]) {
        await tester.tap(find.byTooltip(label));
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 75));
        await plyCheckpoint('$section $label transition');
        await tester.pumpAndSettle();
      }
      await select('Desert', t.common.allInstances);
      expect(fill(), 0);
    }
  });

  testWidgets('narrow inspectors retain launch choices and pinned actions', (
    tester,
  ) async {
    api.worlds[0] = const LibraryWorld(
      id: 'world',
      instanceId: 'Forest',
      folder: 'Caves',
      name: 'Valley 0',
      independent: true,
      modified: 0,
      defaultInstance: 'gone',
    );
    await open(tester, t.resources.worlds);
    tester.view.physicalSize = const Size(800, 600);
    await tester.pumpAndSettle();
    await tap(tester, find.text('Valley 0'));
    expect(find.text(t.resources.unavailable), findsOneWidget);
    expect(find.text(t.resources.backUpTo).hitTestable(), findsOneWidget);
    await plyCheckpoint('independent world');
    await tap(tester, find.byTooltip(t.library.launchOptions));
    await tap(tester, find.text(t.resources.openWith));
    expect(find.text(t.resources.instance), findsOneWidget);
    await tap(tester, find.text(t.common.cancel));
    await tap(tester, find.text(t.resources.servers));
    await tester.drag(find.text('Dunes'), const Offset(0, -240));
    await tester.pumpAndSettle();
    await tap(tester, find.text('Shared'));
    await plyCheckpoint('narrow server');
    await tap(tester, find.byTooltip(t.library.launchOptions));
    expect(find.text(t.resources.joinWith), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    await tap(tester, find.text(t.resources.editServer));
    expect(
      find.byWidgetPredicate(
        (w) => w is EditableText && w.controller.text == 'c.test',
      ),
      findsOneWidget,
    );
    await tap(tester, find.text(t.common.cancel));
    await tap(tester, find.byTooltip(t.common.remove));
    expect(find.text(t.resources.removeServerNotice), findsOneWidget);
    await tap(tester, find.text(t.common.cancel));
    expect(find.text('Shared').hitTestable(), findsNWidgets(2));
  });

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
    await tap(tester, find.byTooltip(t.common.close));
    expect(find.text(api.error!), findsNothing);
    expect(find.text(t.resources.restoreBackup).hitTestable(), findsOneWidget);
  });
}
