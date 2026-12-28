import 'package:dimensions/main.dart' show importLauncherFolder;
import 'package:dimensions/src/rust/api.dart';
import 'package:dimensions/src/rust/frb_generated.dart';
import 'package:dimensions/strings.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:prism_ui/prism_ui.dart';

const _source = '/games/minecraft';

LauncherProfile _profile(
  String loader, {
  String revision = '',
  bool shared = false,
  bool canReuse = false,
}) => LauncherProfile(
  key: 'key-$loader',
  name: 'Survival',
  format: 'Minecraft Launcher',
  version: '1.20.1',
  loader: loader,
  loaderVersion: revision,
  shared: shared,
  canReuse: canReuse,
);

class _Bridge extends Fake implements RustLibApi {
  late List<LauncherProfile> profiles;
  LauncherProfile? inspected;
  (String, String, String, bool)? imported;

  @override
  Future<List<LauncherProfile>> crateApiLauncherProfiles({
    required String source,
  }) async {
    expectSync(source, _source);
    return profiles;
  }

  @override
  Future<MigrationReview> crateApiInspectLauncherProfile({
    required String source,
    required String key,
  }) async {
    expectSync(source, _source);
    final profile = profiles.singleWhere((p) => p.key == key);
    inspected = profile;
    return MigrationReview(
      fingerprint: '$key:snapshot',
      name: profile.name,
      version: profile.version,
      fabric: profile.loader == 'Fabric',
      loader: profile.loaderVersion,
      files: 2,
      bytes: 2048,
    );
  }

  @override
  Future<Instance> crateApiImportLauncher({
    required bool preview,
    required String source,
    required String name,
    required bool reuse,
    required String fingerprint,
  }) async {
    imported = (source, name, fingerprint, reuse);
    final profile = inspected!;
    return Instance(
      id: 'copy',
      name: name,
      version: profile.version,
      loader: profile.loader,
      loaderVersion: profile.loaderVersion,
      archived: false,
      pinned: false,
      memoryMb: 2048,
      lastPlayed: 0,
    );
  }
}

void main() {
  final bridge = _Bridge();
  setUpAll(() => RustLib.initMock(api: bridge));
  tearDownAll(RustLib.dispose);
  late Future<Instance?> result;

  Future<void> open(WidgetTester tester, List<LauncherProfile> profiles) async {
    bridge
      ..profiles = profiles
      ..inspected = null
      ..imported = null;
    const home = SizedBox.shrink(key: ValueKey('import'));
    await tester.pumpWidget(
      PrismApp(localizationsDelegates: const [PrismStrings()], home: home),
    );
    result = importLauncherFolder(tester.element(find.byWidget(home)), _source);
    await tester.pumpAndSettle();
  }

  Future<void> tap(WidgetTester tester, Finder target) async {
    await tester.ensureVisible(target);
    await tester.tap(target);
    await tester.pumpAndSettle();
  }

  testWidgets('same-name profiles import the selected snapshot and cache', (
    tester,
  ) async {
    final forge = _profile(
      'Forge',
      revision: '47.2.0',
      shared: true,
      canReuse: true,
    );
    await open(tester, [_profile('Vanilla'), forge]);
    expect(bridge.inspected, isNull);
    expect(find.textContaining(t.library.sharedGameFolder), findsOneWidget);
    await tap(tester, find.textContaining('Forge 47.2.0'));
    expect(bridge.inspected, forge);
    expect(find.textContaining('Forge 47.2.0'), findsOneWidget);
    expect(find.text(_source), findsOneWidget);
    expect(find.text(t.library.sharedImportWarning), findsOneWidget);
    expect(tester.widget<Checkbox>(find.byType(Checkbox)).value, isFalse);
    await tap(tester, find.text(t.library.reuseSharedResources));
    await tester.enterText(find.byType(EditableText), '  Copy  ');
    await tester.pumpAndSettle();
    await tap(tester, find.text(t.library.importAction));
    expect((await result)?.name, 'Copy');
    expect(bridge.imported, (_source, 'Copy', 'key-Forge:snapshot', true));
  });

  for (final profile in [
    _profile('Vanilla', shared: true),
    _profile('Quilt', revision: '0.27.1'),
  ]) {
    testWidgets('${profile.loader} requires explicit selection', (
      tester,
    ) async {
      await open(tester, [profile]);
      expect(bridge.inspected, isNull);
      await tap(tester, find.text(t.common.cancel));
      expect(await result, isNull);
      expect(bridge.imported, isNull);
    });
  }

  for (final profile in [
    _profile('Vanilla'),
    _profile('Fabric', revision: '0.16.14'),
  ]) {
    testWidgets(
      'isolated ${profile.loader} goes straight to review without cache',
      (tester) async {
        await open(tester, [profile]);
        expect(bridge.inspected, profile);
        expect(find.text(t.library.sharedImportWarning), findsNothing);
        expect(find.byType(Checkbox), findsNothing);
        await tap(tester, find.text(t.library.importAction));
        expect((await result)?.loader, profile.loader);
        expect(bridge.imported, (
          _source,
          profile.name,
          '${profile.key}:snapshot',
          false,
        ));
      },
    );
  }
}
