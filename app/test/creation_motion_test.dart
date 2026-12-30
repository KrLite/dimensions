import 'package:dimensions/filtered_list.dart';
import 'package:dimensions/identity.dart';
import 'package:dimensions/motion.dart';
import 'package:dimensions/strings.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:prism_ui/prism_ui.dart';

Widget _motion(String mode, Widget child) => MediaQuery(
  data: MediaQueryData(disableAnimations: mode != 'full'),
  child: Motion(reduced: mode == 'reduced', child: child),
);

void main() {
  testWidgets(
    'changing motion settles the sheet without replacing the active page',
    (tester) async {
      var mode = 'full';
      var step = 0;
      late StateSetter change;
      await tester.pumpWidget(
        PrismApp(
          localizationsDelegates: const [PrismStrings()],
          home: StatefulBuilder(
            builder: (_, update) {
              change = update;
              return _motion(
                mode,
                CreationSheet(
                  labels: [
                    'Source',
                    'Game',
                    if (step == 2) 'Loader',
                    'Details',
                  ],
                  step: step,
                  onBack: (_) {},
                  child: SizedBox(
                    height: 100 + step * 100.0,
                    child: Center(child: Text('Page $step')),
                  ),
                ),
              );
            },
          ),
        ),
      );
      await tester.pumpAndSettle();
      final close = find.byType(IconButton).last;
      final initial = tester.getCenter(close);
      change(() => step = 1);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 90));
      final current = tester.element(find.text('Page 1'));
      expect(
        tester.getCenter(close).dy,
        inExclusiveRange(initial.dy - 50, initial.dy),
      );
      change(() => mode = 'reduced');
      await tester.pump();
      expect(find.text('Page 0'), findsNothing);
      expect(tester.element(find.text('Page 1')), same(current));
      expect(tester.getCenter(close).dy, initial.dy - 50);

      change(() => step = 2);
      await tester.pump();
      final page = find.text('Page 2');
      final position = tester.getCenter(page);
      final title = tester.getCenter(find.text('Loader'));
      await tester.pump(const Duration(milliseconds: 50));
      expect(tester.getCenter(page), position);
      expect(tester.getCenter(find.text('Loader')), title);
      final fade = tester.widget<FadeTransition>(
        find.ancestor(of: page, matching: find.byType(FadeTransition)).first,
      );
      expect(fade.opacity.value, inExclusiveRange(0, 1));
      change(() => mode = 'off');
      await tester.pump();
      expect(find.text('Page 1'), findsNothing);
      expect(tester.getCenter(page), position);
      expect(tester.getCenter(find.text('Loader')), title);
      change(() => step = 0);
      await tester.pump();
      expect(page, findsNothing);
      expect(tester.getCenter(close), initial);
    },
  );

  testWidgets('a filter change uses the new motion mode in the same frame', (
    tester,
  ) async {
    final scroll = ScrollController();
    addTearDown(scroll.dispose);
    Future<void> show(String mode, List<int> items) => tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: _motion(
          mode,
          FilteredList<int>(
            scroll: scroll,
            extent: 40,
            items: items,
            id: (id) => id,
            row: (id) => Text('Row $id'),
          ),
        ),
      ),
    );
    await show('full', [1, 2, 3]);
    final top = tester.getTopLeft(find.text('Row 1'));
    await show('full', [2, 3]);
    await tester.pump(const Duration(milliseconds: 80));
    await show('reduced', [3]);
    expect(find.text('Row 1'), findsNothing);
    expect(tester.getTopLeft(find.text('Row 3')), top);
    await tester.pump(const Duration(milliseconds: 50));
    expect(tester.getTopLeft(find.text('Row 3')), top);
    expect(find.text('Row 2'), findsOneWidget);
    await show('off', [4]);
    expect(find.text('Row 2'), findsNothing);
    expect(find.text('Row 3'), findsNothing);
    expect(tester.getTopLeft(find.text('Row 4')), top);
  });
}
