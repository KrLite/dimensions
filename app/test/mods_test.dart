import 'dart:io';

import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated_io.dart'
    show ExternalLibrary;
import 'package:dimensions/mods.dart';
import 'package:dimensions/src/rust/api.dart';
import 'package:dimensions/src/rust/frb_generated.dart';
import 'package:dimensions/strings.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:prism_ui/prism_ui.dart';

void main() {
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
    const row = Instance(
      id: '00000000-0000-0000-0000-000000000000',
      name: 'Test',
      version: '26.4.1',
      fabric: true,
      archived: false,
      pinned: false,
      memoryMb: 2048,
      lastPlayed: 0,
    );
    await tester.pumpWidget(
      PrismApp(
        localizationsDelegates: const [PrismStrings()],
        builder: (context, child) => ViewScope(
          size: MediaQuery.sizeOf(context),
          isMobile: false,
          child: child!,
        ),
        home: const Center(
          child: SizedBox(
            width: 490,
            height: 390,
            child: ModsPanel(instance: row, preview: true, locked: false),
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
