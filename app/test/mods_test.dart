import 'dart:async';

import 'package:file_selector/file_selector.dart';
import 'package:dimensions/instance.dart';
import 'package:dimensions/mods.dart';
import 'package:dimensions/pending_writes.dart';
import 'package:dimensions/src/rust/api.dart';
import 'package:dimensions/strings.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:prism_ui/prism_ui.dart';

void main() {
  Instance instance(
    String loader,
    String? loaderVersion, [
    String game = '26.4.1',
  ]) => Instance(
    id: '00000000-0000-0000-0000-000000000000',
    name: 'Test',
    version: game,
    loader: loader,
    loaderVersion: loaderVersion,
    archived: false,
    pinned: false,
    memoryMb: 2048,
    lastPlayed: 0,
  );

  test('loader labels never substitute the supported Fabric version', () {
    expect(instance('Fabric', null).loaderLabel, 'Fabric');
    expect(instance('Fabric', '0.20.0').loaderLabel, 'Fabric 0.20.0');
  });

  test(
    'mod management and Fabric repair have distinct compatibility gates',
    () {
      final neo = instance('NeoForge', '26.3.0.119', '26.3');
      expect(neo.supportsMods, isTrue);
      expect(neo.supportsFabricRepair, isFalse);
      expect(instance('NeoForge', '26.3.0.119').supportsMods, isFalse);
      expect(instance('NeoForge', '26.3.0.118', '26.3').supportsMods, isTrue);
      expect(instance('Fabric', '0.20.0').supportsFabricRepair, isTrue);
      expect(instance('Quilt', '0.30.2', '26.3').supportsMods, isFalse);
      expect(instance('Fabric', '0.20.1').supportsMods, isTrue);
      for (final row in [
        instance('Vanilla', null),
        instance('Fabric', null),
        for (final loader in ['Forge', 'NeoForge', 'Quilt'])
          instance(loader, '0.20.1'),
      ]) {
        expect(row.supportsMods, isFalse, reason: row.loaderLabel);
      }
    },
  );

  testWidgets('online search and installed filters keep distinct input state', (
    tester,
  ) async {
    final row = instance('Fabric', '0.20.1');
    await tester.pumpWidget(
      PrismApp(
        localizationsDelegates: const [PrismStrings()],
        builder: (context, child) => ViewScope(
          size: MediaQuery.sizeOf(context),
          isMobile: false,
          child: child!,
        ),
        home: Center(
          child: SizedBox(
            width: 490,
            height: 390,
            child: ModsPanel(
              instance: row,
              preview: true,
              locked: false,
              submit: (_, _) => fail('Unexpected installation'),
              loadInstalled: ({required id, required preview}) async => [],
              loadUndo: ({required id, required preview}) async => false,
              loadChanges: ({required id, required preview}) async =>
                  const ModChanges(canStage: true, changes: [], conflicts: []),
            ),
          ),
        ),
      ),
    );
    await tester.pump();
    await tester.enterText(find.byType(EditableText), 'local');
    await tester.pump();
    await tester.tap(find.text('Modrinth'));
    await tester.pump();
    expect(find.text('Search'), findsOneWidget);
    await tester.enterText(find.byType(EditableText), 'sodium');
    await tester.pump();
    expect(find.text('Search'), findsOneWidget);
    expect(tester.takeException(), isNull);
    await tester.tap(find.text('Back'));
    await tester.pump();
    expect(find.text('local'), findsOneWidget);
  });

  Future<void> pumpChanges(
    WidgetTester tester, {
    required bool canStage,
    String? fingerprint,
    String? attempt = 'attempt-1',
    List<String> changes = const [],
    List<String> conflicts = const [],
    ModChangesResolver? resolveChanges,
    VoidCallback? loaded,
  }) async {
    await tester.pumpWidget(
      PrismApp(
        localizationsDelegates: const [PrismStrings()],
        builder: (context, child) => ViewScope(
          size: MediaQuery.sizeOf(context),
          isMobile: false,
          child: child!,
        ),
        home: Center(
          child: SizedBox(
            width: 600,
            height: 520,
            child: ModsPanel(
              key: UniqueKey(),
              instance: instance('Fabric', '0.20.1'),
              preview: true,
              locked: true,
              submit: (_, _) => fail('Unexpected installation'),
              loadInstalled: ({required id, required preview}) async => [],
              loadUndo: ({required id, required preview}) async => false,
              loadChanges: ({required id, required preview}) async {
                loaded?.call();
                return ModChanges(
                  canStage: canStage,
                  fingerprint: fingerprint,
                  attempt: attempt,
                  changes: changes,
                  conflicts: conflicts,
                );
              },
              resolveChanges:
                  resolveChanges ??
                  ({
                    required id,
                    required preview,
                    required fingerprint,
                    required keep,
                  }) async {},
            ),
          ),
        ),
      ),
    );
    await tester.pump();
    await tester.pump();
  }

  testWidgets('locked Mods only allow staging for the next launch', (
    tester,
  ) async {
    await pumpChanges(tester, canStage: true, attempt: null);
    var importButton = tester.widget<TextButton>(
      find.widgetWithText(TextButton, 'Import JAR'),
    );
    expect(importButton.onPressed, isNull);

    await pumpChanges(tester, canStage: false);
    importButton = tester.widget<TextButton>(
      find.widgetWithText(TextButton, 'Import JAR'),
    );
    expect(importButton.onPressed, isNull);
    expect(find.text('Changes to mods will apply next launch.'), findsNothing);

    await pumpChanges(tester, canStage: true);
    importButton = tester.widget<TextButton>(
      find.widgetWithText(TextButton, 'Import JAR'),
    );
    expect(importButton.onPressed, isNotNull);
    expect(
      find.text('Changes to mods will apply next launch.'),
      findsOneWidget,
    );
  });

  testWidgets('import rechecks the staged attempt after the file picker', (
    tester,
  ) async {
    var attempt = 'attempt-1';
    var visible = true;
    final pickers = <Completer<XFile?>>[];
    final imports = <String?>[];

    Widget panel() => PrismApp(
      localizationsDelegates: const [PrismStrings()],
      builder: (context, child) => ViewScope(
        size: MediaQuery.sizeOf(context),
        isMobile: false,
        child: child!,
      ),
      home: Center(
        child: SizedBox(
          width: 600,
          height: 520,
          child: ModsPanel(
            key: const ValueKey('attempt-panel'),
            instance: instance('Fabric', '0.20.1'),
            preview: true,
            locked: true,
            visible: visible,
            submit: (_, _) => fail('Unexpected installation'),
            loadInstalled: ({required id, required preview}) async => [],
            loadUndo: ({required id, required preview}) async => false,
            loadChanges: ({required id, required preview}) async => ModChanges(
              canStage: true,
              attempt: attempt,
              changes: const [],
              conflicts: const [],
            ),
            pickFile: () {
              final picker = Completer<XFile?>();
              pickers.add(picker);
              return picker.future;
            },
            importFile:
                ({
                  required id,
                  required preview,
                  required path,
                  attempt,
                }) async {
                  imports.add(attempt);
                },
          ),
        ),
      ),
    );

    await tester.pumpWidget(panel());
    await tester.pump();
    await tester.pump();
    await tester.tap(find.text('Import JAR'));
    await tester.pump();
    expect(pickers, hasLength(1));

    visible = false;
    await tester.pumpWidget(panel());
    attempt = 'attempt-2';
    visible = true;
    await tester.pumpWidget(panel());
    await tester.pump();
    pickers.first.complete(XFile('/tmp/stale.jar'));
    await tester.pump();
    await tester.pump();
    expect(imports, isEmpty);

    await tester.tap(find.text('Import JAR'));
    await tester.pump();
    pickers.last.complete(XFile('/tmp/current.jar'));
    await tester.pump();
    await tester.pump();
    expect(imports, ['attempt-2']);
    expect(pendingWrites.busy, isFalse);
  });

  testWidgets('conflicts require confirmation and keep pending writes active', (
    tester,
  ) async {
    final write = Completer<void>();
    bool? kept;
    String? resolvedFingerprint;
    await pumpChanges(
      tester,
      canStage: true,
      fingerprint: 'world-1',
      changes: const ['Enable Sodium'],
      conflicts: const ['sodium.jar changed outside Dimensions'],
      resolveChanges:
          ({
            required id,
            required preview,
            required fingerprint,
            required keep,
          }) async {
            kept = keep;
            resolvedFingerprint = fingerprint;
            await write.future;
          },
    );
    expect(find.textContaining('Enable Sodium'), findsOneWidget);
    expect(
      find.textContaining('sodium.jar changed outside Dimensions'),
      findsOneWidget,
    );
    expect(find.textContaining('will not be overwritten'), findsOneWidget);

    await tester.tap(find.text('Keep planned changes'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    expect(find.text('Keep these planned changes?'), findsOneWidget);
    await tester.tap(find.text('Keep planned changes').last);
    await tester.pump();
    expect(pendingWrites.busy, isTrue);
    expect(kept, isTrue);
    expect(resolvedFingerprint, 'world-1');

    write.complete();
    await tester.pump();
    await tester.pump();
    expect(pendingWrites.busy, isFalse);
  });

  testWidgets('failed conflict resolution remains refreshable', (tester) async {
    var loads = 0;
    await pumpChanges(
      tester,
      canStage: true,
      fingerprint: 'world-2',
      changes: const ['Disable Iris'],
      conflicts: const ['iris.jar changed outside Dimensions'],
      loaded: () => loads++,
      resolveChanges: ({
        required id,
        required preview,
        required fingerprint,
        required keep,
      }) => Future<void>.error('Files changed again'),
    );
    await tester.tap(find.text('Discard planned changes'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    await tester.tap(find.text('Discard planned changes').last);
    await tester.pump();
    await tester.pump();
    expect(find.text('Files changed again'), findsOneWidget);
    expect(
      find.textContaining('iris.jar changed outside Dimensions'),
      findsOneWidget,
    );
    expect(pendingWrites.busy, isFalse);

    await tester.tap(find.text('Refresh'));
    await tester.pump();
    await tester.pump();
    expect(loads, 2);
    expect(find.text('Files changed again'), findsNothing);
  });
}
