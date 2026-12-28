import 'package:dimensions/home.dart';
import 'package:dimensions/src/rust/api.dart';
import 'package:dimensions/strings.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:prism_ui/prism_ui.dart';

void main() {
  testWidgets('deck scrubs locally and commits once on release', (
    tester,
  ) async {
    final rows = [
      for (final name in ['North', 'East', 'South'])
        Instance(
          id: name,
          name: name,
          version: '26.3',
          loader: name == 'South' ? 'NeoForge' : 'Vanilla',
          loaderVersion: name == 'South' ? '26.3.7' : null,
          archived: false,
          pinned: false,
          memoryMb: 2048,
          lastPlayed: 1,
        ),
    ];
    final selected = <Instance>[];
    await tester.pumpWidget(
      PrismApp(
        localizationsDelegates: const [PrismStrings()],
        builder: (context, child) => ViewScope(
          size: MediaQuery.sizeOf(context),
          isMobile: false,
          child: child!,
        ),
        home: Home(
          current: rows.first,
          recent: rows,
          coverPath: null,
          onPlay: () {},
          onEdit: () {},
          onSelect: selected.add,
          playLabel: 'Play',
        ),
      ),
    );
    await tester.pumpAndSettle();
    final from = tester.getCenter(find.text('North').last);
    final to = tester.getCenter(find.text('South'));
    for (final cancel in [true, false]) {
      final gesture = await tester.startGesture(from);
      await gesture.moveBy(const Offset(28, 0));
      await gesture.moveTo(to);
      await tester.pumpAndSettle();
      expect(find.text('South'), findsNWidgets(2));
      expect(find.textContaining('NeoForge 26.3.7'), findsOneWidget);
      expect(selected, isEmpty);
      if (cancel) {
        await gesture.cancel();
      } else {
        await gesture.up();
      }
      await tester.pumpAndSettle();
      if (cancel) {
        expect(selected, isEmpty);
        expect(find.text('North'), findsNWidgets(2));
        expect(find.text('Minecraft ${rows.first.version}'), findsOneWidget);
        expect(find.textContaining('NeoForge 26.3.7'), findsNothing);
      }
    }
    expect(selected, [rows.last]);
  });
}
