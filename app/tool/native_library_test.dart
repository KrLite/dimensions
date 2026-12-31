import 'dart:io';

import 'package:dimensions/main.dart' show Workspace;
import 'package:dimensions/strings.dart';
import 'package:flutter/widgets.dart';
import 'package:prism_ui/prism_ui.dart';
import 'package:dimensions/src/rust/api.dart';
import 'package:dimensions/src/rust/frb_generated.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart'
    show ExternalLibrary;
import 'package:flutter_test/flutter_test.dart';

void main() {
  final env = Platform.environment;
  final home = env['DIMENSIONS_TEST_HOME'];
  if (home == null ||
      !RegExp(r'/dimensions-library-[^/]+$').hasMatch(home) ||
      env['HOME'] != home ||
      env['XDG_DATA_HOME'] != home ||
      !(Platform.isMacOS || Platform.isLinux)) {
    throw StateError(
      'Run dart tool/native_library.dart in an isolated process',
    );
  }
  final support = Platform.isMacOS ? '$home/Library/Application Support' : home;
  final games = '$support/Dimensions Preview/games';
  TestWidgetsFlutterBinding.ensureInitialized();
  setUpAll(() async {
    // flutter_tester builds a standalone library rather than an app framework.
    final name = Platform.isMacOS
        ? 'macos/libdimensions_bridge.dylib'
        : 'linux/libdimensions_bridge.so';
    final binary = File('build/native_assets/$name');
    await RustLib.init(
      externalLibrary: ExternalLibrary.open(binary.absolute.path),
    );
  });
  tearDownAll(RustLib.dispose);
  if (env['DIMENSIONS_PHASE'] == 'workspace') {
    testWidgets(
      'real bridge: groups, resources, duplicate, branch and return to source',
      _workspace,
    );
    return;
  }
  test('real native library: ${env['DIMENSIONS_PHASE']}', () async {
    if (env['DIMENSIONS_PHASE'] == 'branch-reopen') {
      final config = await settingsGet(preview: true);
      expect((config.accent, config.customHue), ('custom', 172));
      await recoverBranches(preview: true);
      final rows = await listInstances(preview: true);
      final branch = rows.singleWhere((row) => row.sourceId != null);
      final source = rows.singleWhere((row) => row.id == branch.sourceId);
      expect((await branchSource(preview: true, id: branch.id))?.id, source.id);
      expect(
        (await branchFamily(preview: true, id: source.id)).children.single.id,
        branch.id,
      );
      expect(await instanceGroups(preview: true), contains('Experiments'));
      await batchArchive(preview: true, ids: [source.id], archived: true);
      expect(await branchSource(preview: true, id: branch.id), isNull);
      expect(
        (await branchFamily(preview: true, id: branch.id)).origin!.archived,
        isTrue,
      );
      expect(
        (await branchComparison(preview: true, id: branch.id)).configs,
        isEmpty,
      );
      expect(
        (await listPacks(
          preview: true,
          id: branch.id,
          shaders: false,
        )).single.name,
        'Forest',
      );
      await batchArchive(preview: true, ids: [source.id], archived: false);
      expect((await branchSource(preview: true, id: branch.id))?.id, source.id);
      await batchArchive(preview: true, ids: [source.id], archived: true);
      final plan = await previewInstanceRemoval(preview: true, id: source.id);
      expect(plan.worlds, isEmpty);
      await deleteArchivedInstance(
        preview: true,
        id: source.id,
        fingerprint: plan.fingerprint,
        confirmedPrivate: const [],
      );
      expect(await Directory('$games/${source.id}').exists(), isFalse);
      final merge = await mergeInstanceArchive(preview: true);
      expect(merge.changed, isFalse);
      expect(merge.blocked, isEmpty);
      final remaining = await listInstances(preview: true);
      expect(remaining.map((r) => r.id), isNot(contains(source.id)));
      expect(await branchSource(preview: true, id: branch.id), isNull);
      expect(
        (await listPacks(
          preview: true,
          id: branch.id,
          shaders: false,
        )).single.name,
        'Forest',
      );
      return;
    }
    if (env['DIMENSIONS_PHASE'] == 'create') {
      expect(await listInstances(preview: true), isEmpty);
      await settingsPatch(
        preview: true,
        patch: const AppSettingsPatch(accent: 'custom', customHue: 172),
      );
      await editInstanceGroup(preview: true, name: '  Creative  ');
      final row = await createInstance(
        name: 'Mountain',
        version: '26.3',
        loader: 'Vanilla',
        preview: true,
        group: 'Survival',
      );
      await groupInstances(preview: true, ids: [row.id], group: 'Creative');
      final asset = File('$games/${row.id}/resourcepacks/Forest/pack.mcmeta');
      await asset.create(recursive: true);
      await asset.writeAsString(
        '{"pack":{"description":"Forest","pack_format":32}}',
      );
      final copy = await copyInstance(
        preview: true,
        id: row.id,
        name: 'Forest copy',
      );
      expect(copy.id, isNot(row.id));
      expect(
        await File('$games/${copy.id}/resourcepacks/Forest/pack.mcmeta')
            .readAsString(),
        await asset.readAsString(),
      );
      for (final id in [row.id, copy.id]) {
        final items = await listPacks(id: id, preview: true, shaders: false);
        expect(items.single.name, 'Forest');
        expect(await listPacks(id: id, preview: true, shaders: true), isEmpty);
      }
      await editInstanceGroup(
        preview: true,
        previous: 'Creative',
        name: 'Renamed',
      );
    } else {
      expect(
        await instanceGroups(preview: true),
        unorderedEquals(['Renamed', 'Survival']),
      );
      final rows = await listInstances(preview: true);
      expect(
        rows.map((r) => r.name),
        unorderedEquals(['Forest copy', 'Mountain']),
      );
      final original = rows.singleWhere((r) => r.name == 'Mountain');
      final layouts = await instanceLayouts(preview: true);
      expect(layouts.singleWhere((r) => r.id == original.id).group, 'Renamed');
      await editInstanceGroup(preview: true, previous: 'Renamed');
      expect(await instanceGroups(preview: true), ['Survival']);
      expect(await listInstances(preview: true), hasLength(2));
    }
  });
}

Future<void> _workspace(WidgetTester tester) async {
  LocaleSettings.setLocaleSync(AppLocale.en);
  tester.view.devicePixelRatio = 1;
  tester.view.physicalSize = const Size(1000, 675);
  // Native messages return on the real event loop, outside fake frame time.
  Future<void> waitFor(Finder target) async {
    for (var i = 0; i < 150; i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 12)),
      );
      await tester.pump(const Duration(milliseconds: 32));
      if (target.hitTestable().evaluate().isNotEmpty) {
        await tester.pump(const Duration(milliseconds: 500));
        if (target.hitTestable().evaluate().isNotEmpty) return;
      }
    }
    fail('Did not reach $target');
  }

  Future<void> click(Finder target) async {
    await waitFor(target);
    await tester.tap(target.hitTestable().first);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 500));
  }

  await tester.pumpWidget(
    PrismApp(
      liquidGlass: LiquidGlassQuality.standard,
      localizationsDelegates: const [PrismStrings()],
      builder: (c, child) =>
          ViewScope(size: MediaQuery.sizeOf(c), isMobile: false, child: child!),
      home: const Workspace(),
    ),
  );
  await click(find.text('Library'));
  await click(find.byTooltip(t.library.addGroup));
  await tester.enterText(find.byType(EditableText), 'Experiments');
  await tester.pump();
  await click(find.text(t.common.save));
  await waitFor(find.text('Experiments'));
  await click(find.text('Mountain'));
  await click(find.bySemanticsLabel(t.library.packs));
  await waitFor(find.text('Forest'));
  await click(
    find.descendant(
      of: find.byType(ConnectedButtonGroup),
      matching: find.bySemanticsLabel(t.common.settings),
    ),
  );
  await click(find.text(t.common.more));
  await click(find.text(t.library.duplicateInstance));
  await waitFor(find.text('Mountain ${t.library.copySuffix}'));
  final instances = await tester.runAsync(() => listInstances(preview: true));
  expect(instances, hasLength(3));
  final copy = instances!.singleWhere(
    (r) => r.name == 'Mountain ${t.library.copySuffix}',
  );
  Finder moreFor(Instance row) => find.descendant(
    of: find.byKey(ValueKey(row.id)),
    matching: find.text(t.common.more),
  );
  await click(moreFor(copy));
  await click(find.text(t.branches.create));
  await click(find.text(t.creation.create));
  // The same text is already present in the dialog's editable name field.
  await waitFor(
    find.descendant(
      of: find.byType(Workspace),
      matching: find.text(t.branches.name(source: copy.name)),
    ),
  );
  final rows = await tester.runAsync(() => listInstances(preview: true));
  final branch = rows!.singleWhere((r) => r.sourceId == copy.id);
  await click(moreFor(branch));
  await click(find.text(t.branches.family));
  await click(find.text(t.branches.compare));
  await waitFor(find.text(t.branches.unchanged));
  await click(find.text(t.common.close));
  await click(moreFor(branch));
  await click(find.text(t.branches.goBack));
  await waitFor(moreFor(copy));
  expect(
    await tester.runAsync(() => instanceGroups(preview: true)),
    contains('Experiments'),
  );
  await tester.pumpWidget(const SizedBox.shrink());
}
