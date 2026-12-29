import 'dart:io';

import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated_io.dart'
    show ExternalLibrary;
import 'package:dimensions/instance.dart';
import 'package:dimensions/mods.dart';
import 'package:dimensions/src/rust/api.dart';
import 'package:dimensions/src/rust/frb_generated.dart';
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
    final library = Platform.isMacOS
        ? 'libdimensions_bridge.dylib'
        : Platform.isWindows
        ? 'dimensions_bridge.dll'
        : 'libdimensions_bridge.so';
    await tester.runAsync(
      () => RustLib.init(
        externalLibrary: ExternalLibrary.open(
          'build/native_assets/${Platform.operatingSystem}/$library',
        ),
      ),
    );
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
}
