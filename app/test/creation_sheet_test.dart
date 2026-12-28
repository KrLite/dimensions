import 'package:dimensions/identity.dart';
import 'package:dimensions/step_indicator.dart';
import 'package:dimensions/strings.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:prism_ui/prism_ui.dart';

void main() {
  Future<void> open(
    WidgetTester tester, {
    bool instant = false,
    bool extra = false,
  }) async {
    var step = 0;
    final labels = [
      'Source',
      'Minecraft version',
      'Loader',
      if (extra) 'Fabric version',
      'Details',
    ];
    await tester.pumpWidget(
      PrismApp(
        localizationsDelegates: const [PrismStrings()],
        home: MediaQuery(
          data: MediaQueryData(disableAnimations: instant),
          child: StatefulBuilder(
            builder: (context, update) => CreationSheet(
              step: step,
              labels: labels,
              onBack: (i) => update(() => step = i),
              child: SizedBox(
                height: step == 0 ? 130 : 360,
                child: Center(
                  child: TextButton(
                    onPressed: step == labels.length - 1
                        ? null
                        : () => update(() => step++),
                    child: Text('Page $step'),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
  }

  testWidgets('Only content slides as the sheet grows and shrinks', (
    tester,
  ) async {
    await open(tester);
    final rail = find.byType(StepIndicator);
    final close = find.byType(IconButton).last;
    final origin = tester.getCenter(close);
    expect(
      tester.getCenter(find.text('Source')).dx,
      lessThan(tester.getCenter(rail).dx),
    );
    await tester.tap(find.text('Page 0'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 140));
    final middle = tester.getCenter(close);
    expect(middle.dx, origin.dx);
    expect(middle.dy, lessThan(origin.dy));
    expect(tester.getCenter(find.text('Page 0')).dx, lessThan(400));
    expect(tester.getCenter(find.text('Page 1')).dx, greaterThan(400));
    await tester.pumpAndSettle();
    expect(tester.getCenter(close).dy, lessThan(middle.dy));
    final left = tester.getCenter(find.text('1')).dx;
    final right = tester.getCenter(find.text('3')).dx;
    expect(
      tester.getCenter(find.text('Minecraft version')).dx,
      closeTo((left + right) / 2, 1),
    );
    expect(
      tester.getCenter(find.text('Minecraft version')).dx,
      lessThan(tester.getCenter(rail).dx),
    );
    expect(find.byType(IconButton), findsOneWidget);
    await tester.tap(find.text('1'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 140));
    expect(tester.getCenter(close).dx, origin.dx);
    expect(tester.getCenter(find.text('Page 0')).dx, lessThan(400));
    expect(tester.getCenter(find.text('Page 1')).dx, greaterThan(400));
    await tester.pumpAndSettle();
    expect(tester.getCenter(close), origin);
  });

  for (final extra in [false, true]) {
    testWidgets(
      'Only completed steps allow jumps (${extra ? 5 : 4} steps), with motion off',
      (tester) async {
        await open(tester, instant: true, extra: extra);
        final end = extra ? 4 : 3;
        await tester.tap(find.text('${end + 1}'));
        await tester.pump();
        expect(find.text('Page 0'), findsOneWidget);
        for (int i = 0; i < end; i++) {
          await tester.tap(find.text('Page $i'));
          await tester.pump();
          expect(find.text('Page $i'), findsNothing);
        }
        expect(
          tester.getCenter(find.text('Details')).dx,
          greaterThan(tester.getCenter(find.byType(StepIndicator)).dx),
        );
        await tester.tap(find.text('2'));
        await tester.pump();
        expect(find.text('Page 1'), findsOneWidget);
        expect(find.text('Details'), findsNothing);
      },
    );
  }
}
