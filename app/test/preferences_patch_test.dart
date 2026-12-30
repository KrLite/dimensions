import 'dart:io';
import 'dart:ui' show SemanticsAction;

import 'package:dimensions/accent.dart';
import 'package:dimensions/app_icon.dart';
import 'package:dimensions/app_theme.dart';
import 'package:dimensions/main.dart' show DimensionsApp, Workspace;
import 'package:dimensions/pending_writes.dart';
import 'package:dimensions/src/rust/api.dart';
import 'package:dimensions/src/rust/frb_generated.dart';
import 'package:dimensions/strings.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:prism_ui/icons/icons.dart';
import 'package:prism_ui/prism_ui.dart';

import 'ply_checkpoint.dart';

// flutter_tester is not inside the app bundle. Only redirect its icon reads.
final class _BundleIcons extends IOOverrides {
  _BundleIcons(this.directory);
  final Directory directory;
  final expected = File(Platform.resolvedExecutable).parent.uri
      .resolve(Platform.isMacOS ? '../Resources/icons/' : 'data/icons/');

  @override
  File createFile(String path) {
    final file = super.createFile(path);
    if (file.parent.uri != expected) return file;
    return super.createFile(
      directory.uri.resolve(file.uri.pathSegments.last).toFilePath(),
    );
  }
}

class _Bridge extends Fake implements RustLibApi {
  @override
  Future<void> crateApiRecoverBranches({required bool preview}) async {}

  @override
  Future<ContinueTarget?> crateApiContinueTarget({
    required bool preview,
  }) async => null;

  String games = '/old';
  String accent = 'purple';
  int customHue = 261;
  int memoryMb = 2048;
  List<Instance> instances = const [];
  final moves = <(String, String)>[];
  final patches = <AppSettingsPatch>[];

  @override
  Future<AppSettings> crateApiSettingsGet({required bool preview}) async =>
      AppSettings(
        accent: accent,
        customHue: customHue,
        appIcon: 'obsidian',
        darkAppIcon: 'obsidian',
        useDarkAppIcon: false,
        appearance: 'system',
        language: 'system',
        motion: 'off',
        memoryMb: memoryMb,
        javaRuntimes: const [
          JavaRuntimeSetting(major: 21, path: '/jdk-21'),
          JavaRuntimeSetting(major: 25, path: '/jdk-25'),
        ],
        games: games,
      );
  @override
  Future<AppSettings> crateApiSettingsPatch({
    required bool preview,
    required AppSettingsPatch patch,
  }) async {
    patches.add(patch);
    accent = patch.accent ?? accent;
    customHue = patch.customHue ?? customHue;
    memoryMb = patch.memoryMb ?? memoryMb;
    return crateApiSettingsGet(preview: preview);
  }

  @override
  Future<AppSettings> crateApiRelocateGames({
    required bool preview,
    required String expectedSource,
    required String destination,
  }) async {
    moves.add((expectedSource, destination));
    if (games != expectedSource) throw 'Already moved';
    games = destination;
    return crateApiSettingsGet(preview: preview);
  }

  @override
  Future<List<SessionProbe>> crateApiSessionProbes({
    required List<TrackedSession> tracked,
    required bool preview,
  }) async => [];
  @override
  Future<List<Instance>> crateApiListInstances({required bool preview}) async =>
      instances;
  @override
  Future<List<String>> crateApiInstanceGroups({required bool preview}) async =>
      const [];

  @override
  Future<List<InstanceLayout>> crateApiInstanceLayouts({
    required bool preview,
  }) async => [];
  @override
  Future<List<Profile>> crateApiAccountsList({required bool preview}) async =>
      [];
  @override
  Future<bool> crateApiMirrorEnabled({required bool preview}) async => false;
  @override
  Future<DownloadSettings> crateApiDownloadSettings({
    required bool preview,
  }) async => const DownloadSettings(proxy: '', offline: false);
  @override
  Future<List<String>> crateApiPanorama({
    required bool preview,
    required String version,
  }) async => [];
}

void main() {
  late _Bridge bridge;
  final icons = Platform.environment['DIMENSIONS_TEST_ICONS'];
  setUp(() {
    if (icons != null) {
      IOOverrides.global = _BundleIcons(Directory(icons));
      addTearDown(() => IOOverrides.global = null);
    }
    bridge = _Bridge();
    RustLib.initMock(api: bridge);
  });
  tearDown(RustLib.dispose);

  Future<void> open(
    WidgetTester tester,
    Size size,
    ThemeMode theme, {
    bool liveTheme = false,
  }) async {
    tester.view.physicalSize = size;
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      const MethodChannel('dev.krlite.dimensions/icon'),
      (_) async => true,
    );
    await tester.pumpWidget(
      liveTheme
          ? TranslationProvider(child: const DimensionsApp())
          : PrismApp(
              theme: appTheme(Brightness.light),
              darkTheme: appTheme(Brightness.dark),
              themeMode: theme,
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
    await tester.pumpAndSettle();
    // Start decoding outside fake time, before the drawer requests these files.
    if (icons != null) {
      final context = tester.element(find.byType(Workspace));
      await tester.runAsync(() async {
        for (final file in Directory(icons).listSync().whereType<File>()) {
          if (!file.path.endsWith('.png')) continue;
          final icon = ResizeImage.resizeIfNeeded(128, null, FileImage(file));
          await precacheImage(icon, context);
        }
      });
    }
  }

  Future<void> exerciseSlider(
    WidgetTester tester, {
    required String label,
    required String value,
    required String lower,
    required String higher,
    required String back,
  }) async {
    final node = find.semantics.byValue(value);
    expect(
      node.evaluate().single,
      isSemantics(
        label: label,
        isSlider: true,
        isFocusable: true,
        increasedValue: higher,
        decreasedValue: lower,
        hasIncreaseAction: true,
        hasDecreaseAction: true,
      ),
    );
    final ring = find.ancestor(
      of: find.byType(Slider),
      matching: find.byWidgetPredicate((widget) {
        if (widget case DecoratedBox(
          position: DecorationPosition.foreground,
          decoration: ShapeDecoration(shape: OutlinedBorder(:final side)),
        )) {
          return side.style == BorderStyle.solid && side.width > 0;
        }
        return false;
      }),
    );
    expect(ring, findsNothing);
    tester.semantics.performAction(node, SemanticsAction.focus);
    await tester.pumpAndSettle();
    expect(node.evaluate().single, isSemantics(isFocused: true));
    expect(ring, findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
    await tester.pumpAndSettle();
    final next = find.semantics.byValue(higher);
    expect(
      next.evaluate().single,
      isSemantics(label: label, decreasedValue: back, isFocused: true),
    );
    tester.semantics.decrease(next);
    await tester.pumpAndSettle();
    expect(
      find.semantics.byValue(back).evaluate().single,
      isSemantics(label: label),
    );
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.pumpAndSettle();
    expect(ring, findsNothing);
  }

  testWidgets('settings switches each expose their own name and state', (
    tester,
  ) async {
    await open(tester, const Size(1200, 1500), ThemeMode.system);
    await tester.tap(find.byTooltip(t.common.settings));
    await tester.pumpAndSettle();
    for (final label in [
      t.preferences.darkModeAppIcon,
      t.preferences.useCachedFilesOnly,
    ]) {
      await tester.ensureVisible(find.text(label));
      await tester.pumpAndSettle();
      final control = find.semantics.byPredicate(
        (node) =>
            node.label == label &&
            node.getSemanticsData().hasAction(SemanticsAction.tap),
      );
      expect(
        control.evaluate().single,
        isSemantics(
          label: label,
          hasToggledState: true,
          isToggled: false,
          hasTapAction: true,
        ),
      );
    }
  });

  testWidgets(
    'default memory announces MB and commits keyboard and semantic steps',
    (tester) async {
      await open(tester, const Size(1200, 1050), ThemeMode.system);
      await tester.tap(find.byTooltip(t.common.settings));
      await tester.pumpAndSettle();
      await exerciseSlider(
        tester,
        label: t.preferences.memoryForNewInstances,
        value: '2048 MB',
        lower: '1024 MB',
        higher: '3072 MB',
        back: '2048 MB',
      );
      expect(bridge.patches.map((p) => p.memoryMb), [3072, 2048]);
    },
  );

  testWidgets(
    'instance memory snaps an off-grid value without changing defaults',
    (tester) async {
      bridge.instances = const [
        Instance(
          id: 'workshop',
          name: 'Workshop',
          version: '26.3',
          loader: 'Vanilla',
          memoryMb: 2304,
          archived: false,
          pinned: false,
          lastPlayed: 0,
        ),
      ];
      await open(tester, const Size(1200, 1050), ThemeMode.system);
      await tester.tap(find.text(t.navigation.instanceLibrary));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Workshop').hitTestable().first);
      await tester.pumpAndSettle();
      await exerciseSlider(
        tester,
        label: t.library.maximumMemory,
        value: '2304 MB',
        lower: '1024 MB',
        higher: '3072 MB',
        back: '2048 MB',
      );
      expect(bridge.patches, isEmpty);
      expect(find.text(t.common.save), findsOneWidget);
    },
  );

  testWidgets('custom hue announces and commits degrees', (tester) async {
    bridge.accent = 'custom';
    bridge.customHue = 180;
    await open(
      tester,
      const Size(1200, 1050),
      ThemeMode.system,
      liveTheme: true,
    );
    await tester.tap(find.byTooltip(t.common.settings));
    await tester.pumpAndSettle();
    await exerciseSlider(
      tester,
      label: t.preferences.hue,
      value: '180°',
      lower: '179°',
      higher: '181°',
      back: '180°',
    );
    expect(bridge.patches.map((p) => p.customHue), [181, 180]);
  });

  testWidgets(
    'material preview follows the settings drawer without writing preferences',
    (tester) async {
      await open(
        tester,
        const Size(1000, 675),
        ThemeMode.system,
        liveTheme: true,
      );
      await tester.tap(find.byTooltip(t.common.settings));
      await tester.pumpAndSettle();
      final accent = find.byTooltip(t.preferences.accentPurple);
      for (var i = 0; i < 3; i++) {
        final root = tester.element(find.byType(Workspace));
        final control = tester.element(accent);
        expect(LiquidGlassScope.of(control), LiquidGlassScope.of(root));
        expect(
          LiquidGlassScope.qualityOf(control),
          LiquidGlassScope.qualityOf(root),
        );
        await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
        await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
        await tester.sendKeyEvent(LogicalKeyboardKey.keyM);
        await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
        await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
        await tester.pumpAndSettle();
      }
      expect(bridge.patches, isEmpty);
    },
  );

  for (final theme in [ThemeMode.light, ThemeMode.dark]) {
    testWidgets('accent ${theme.name} writes only the chosen hue', (
      tester,
    ) async {
      tester.platformDispatcher.platformBrightnessTestValue =
          theme == ThemeMode.light ? Brightness.light : Brightness.dark;
      addTearDown(tester.platformDispatcher.clearPlatformBrightnessTestValue);
      await open(tester, const Size(1000, 675), theme, liveTheme: true);
      Color primary() =>
          tester.element(find.byType(Workspace)).colorScheme.primary;
      final purple = primary();
      await tester.tap(find.byTooltip(t.common.settings));
      await tester.pumpAndSettle();
      Future<void> choose(String label) async {
        await tester.tap(find.byTooltip(label));
        await tester.pumpAndSettle();
      }

      await choose(t.preferences.accentBlue);
      expect(bridge.patches.single.accent, 'blue');
      expect(primary(), isNot(purple));
      await choose(t.preferences.accentCustom);
      final slider = find.byType(Slider).first;
      final bounds = tester.getRect(slider);
      final gesture = await tester.startGesture(
        bounds.centerLeft + const Offset(20, 0),
      );
      await gesture.moveTo(bounds.center);
      await tester.pump();
      expect(bridge.patches, hasLength(2));
      final preview = primary();
      expect(preview, isNot(purple));
      await gesture.up();
      await tester.pumpAndSettle();
      expect(bridge.patches.last.customHue, 180);
      expect(primary(), preview);
      Color customFill() => tester
          .widgetList<DecoratedBox>(
            find.descendant(
              of: find.byTooltip(t.preferences.accentCustom),
              matching: find.byType(DecoratedBox),
            ),
          )
          .map((box) => box.decoration)
          .whereType<BoxDecoration>()
          .lastWhere((d) => d.shape == BoxShape.circle)
          .color!;
      expect(customFill(), accentAt(180));
      expect(
        tester
            .widgetList<AppIconPreview>(find.byType(AppIconPreview))
            .map((item) => item.seed),
        everyElement(accentAt(180)),
      );
      expect(
        find.descendant(
          of: find.byTooltip(t.preferences.accentCustom),
          matching: find.byType(GlyphIcon),
        ),
        findsOneWidget,
      );
      await plyCheckpoint('custom hue');
      await choose(t.preferences.accentPurple);
      expect(customFill(), isNot(accentAt(180)));
      await plyCheckpoint('default purple');
      expect(bridge.patches.last.customHue, isNull);
      expect(primary(), purple);
      await choose(t.preferences.accentCustom);
      expect(tester.widget<Slider>(slider).value, 180);
      final list = find
          .ancestor(of: slider, matching: find.byType(ListView))
          .first;
      await tester.drag(list, const Offset(0, -182));
      await tester.pumpAndSettle();
      await plyCheckpoint('settings under header');
    });
    for (final size in [const Size(800, 600), const Size(1000, 675)]) {
      final viewport = '${size.width.toInt()}x${size.height.toInt()}';
      testWidgets('Workspace ${theme.name} $viewport', (tester) async {
        await open(tester, size, theme);
        final settings = find.byTooltip(t.common.settings);
        expect(settings.hitTestable(), findsOneWidget);
        await plyCheckpoint('home');
        await tester.tap(settings);
        await tester.pumpAndSettle();
        final close = find.byTooltip(t.common.close);
        expect(close.hitTestable(), findsOneWidget);
        expect(find.text('Appearance'), findsOneWidget);
        await plyCheckpoint('settings');
        final list = find
            .ancestor(
              of: find.text('Appearance'),
              matching: find.byType(ListView),
            )
            .first;
        await tester.drag(list, const Offset(0, -182));
        await tester.pumpAndSettle();
        await plyCheckpoint('purple under header');
        await tester.tap(close);
        await tester.pumpAndSettle();
        expect(find.text('Appearance'), findsNothing);
        await tester.tap(find.byTooltip(t.navigation.downloads));
        await tester.pumpAndSettle();
        expect(find.text('No downloads'), findsOneWidget);
        await plyCheckpoint('downloads');
        await tester.tap(close);
        await tester.pumpAndSettle();
        expect(settings.hitTestable(), findsOneWidget);
        expect(bridge.moves, isEmpty);
        expect(bridge.patches, isEmpty);
      });
    }
  }
  testWidgets(
    'cancel leaves storage alone and a stale confirmation refreshes the visible source',
    (tester) async {
      await open(tester, const Size(1200, 1050), ThemeMode.system);
      Future<void> tap(String label) async {
        await tester.tap(find.text(label).last);
        await tester.pumpAndSettle();
      }

      await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.comma);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
      await tester.pumpAndSettle();
      await tap('/old');
      await tap('Default folder');
      expect(find.text('Move all game files?'), findsOneWidget);
      await plyCheckpoint('confirm relocation');
      expect(pendingWrites.busy, isFalse);
      await tap('Cancel');
      expect(bridge.moves, isEmpty);
      await tap('/old');
      await tap('Default folder');
      bridge.games = '/other';
      await tap('Move');
      expect(bridge.moves, [('/old', '')]);
      expect(bridge.patches, isEmpty);
      expect(find.text('/other'), findsOneWidget);
      expect(find.text('Already moved'), findsOneWidget);
      await plyCheckpoint('stale relocation');
      expect(pendingWrites.busy, isFalse);
      await tap('Java runtimes');
      await tester.ensureVisible(find.text('/jdk-21').last);
      await tester.pumpAndSettle();
      await tap('/jdk-21');
      await tap('Automatic');
      expect(bridge.patches.single.javaRuntimes, [
        const JavaRuntimeSetting(major: 21, path: ''),
      ]);
      expect(bridge.patches.single.language, isNull);
      expect(bridge.moves.length, 1);
    },
  );
}
