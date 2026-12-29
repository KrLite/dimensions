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
    await tester.tapAt(tester.getCenter(find.text('1')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 140));
    expect(tester.getCenter(close).dx, origin.dx);
    expect(tester.getCenter(find.text('Page 0')).dx, lessThan(400));
    expect(tester.getCenter(find.text('Page 1')).dx, greaterThan(400));
    await tester.pumpAndSettle();
    expect(tester.getCenter(close), origin);
  });

  testWidgets(
    'Modpack steps follow the sheet on every frame without squeezing titles',
    (tester) async {
      tester.view.physicalSize = const Size(1152, 800);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      var wide = false;
      await tester.pumpWidget(
        PrismApp(
          localizationsDelegates: const [PrismStrings()],
          home: StatefulBuilder(
            builder: (context, update) => CreationSheet(
              step: wide ? 1 : 0,
              labels: const ['New instance', 'Modrinth', 'Version', 'Details'],
              wide: wide,
              onBack: (_) => update(() => wide = false),
              child: SizedBox(
                key: ValueKey(wide ? 'wide' : 'narrow'),
                height: wide ? 350 : 130,
                child: Center(
                  child: TextButton(
                    onPressed: () => update(() => wide = !wide),
                    child: const Text('Toggle'),
                  ),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final rail = find.byType(StepIndicator);
      final last = find.text('4');
      final inset = tester.getTopRight(rail).dx - tester.getCenter(last).dx;
      final title = find.text('New instance');
      double paintedWidth(Finder text) =>
          tester.getTopRight(text).dx - tester.getTopLeft(text).dx;
      final titleWidth = paintedWidth(title);
      for (final goingWide in [true, false]) {
        await tester.tap(find.text('Toggle'));
        await tester.pump();
        var width = tester.getSize(rail).width;
        for (var i = 0; i < 7; i++) {
          await tester.pump(const Duration(milliseconds: 40));
          final next = tester.getSize(rail).width;
          if (i == 0) {
            expect(title, findsOneWidget);
            expect(
              tester.getSize(find.byKey(const ValueKey('wide'))).width,
              840,
            );
            expect(
              tester.getSize(find.byKey(const ValueKey('narrow'))).width,
              500,
            );
            expect(find.text('Modrinth'), findsOneWidget);
          }
          expect(
            next,
            goingWide ? greaterThanOrEqualTo(width) : lessThanOrEqualTo(width),
          );
          expect(
            tester.getTopRight(rail).dx - tester.getCenter(last).dx,
            closeTo(inset, .1),
          );
          if (title.evaluate().isNotEmpty) {
            expect(paintedWidth(title), closeTo(titleWidth, .1));
          }
          width = next;
        }
        await tester.pumpAndSettle();
        expect(
          find.text(goingWide ? 'Modrinth' : 'New instance'),
          findsOneWidget,
        );
      }
    },
  );

  testWidgets('Loader version grows between loader and details and reverses', (
    tester,
  ) async {
    var extra = false;
    late StateSetter change;
    await tester.pumpWidget(
      PrismApp(
        localizationsDelegates: const [PrismStrings()],
        home: Center(
          child: SizedBox(
            width: 420,
            child: StatefulBuilder(
              builder: (_, setState) {
                change = setState;
                return StepIndicator(
                  labels: [
                    'New',
                    'Game',
                    'Loader',
                    if (extra) 'Fabric version',
                    'Details',
                  ],
                  current: extra ? 3 : 2,
                  onBack: null,
                );
              },
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    double second() => tester.getCenter(find.text('2')).dx;
    final start = second();
    final end = tester.getCenter(find.text('4')).dx;
    change(() => extra = true);
    await tester.pump();
    expect(second(), closeTo(start, .1));
    await tester.pump(const Duration(milliseconds: 140));
    final halfway = second();
    expect(halfway, lessThan(start));
    expect(tester.getCenter(find.text('5')).dx, closeTo(end, .1));
    await tester.pumpAndSettle();
    final expanded = second();
    expect(expanded, lessThan(halfway));
    expect(find.text('Fabric version'), findsOneWidget);
    change(() => extra = false);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 140));
    expect(second(), greaterThan(expanded));
    expect(second(), lessThan(start));
    await tester.pumpAndSettle();
    expect(second(), closeTo(start, .1));
    expect(find.text('5'), findsNothing);
  });

  for (final extra in [false, true]) {
    testWidgets(
      'Only completed steps allow jumps (${extra ? 5 : 4} steps), with motion off',
      (tester) async {
        await open(tester, instant: true, extra: extra);
        final end = extra ? 4 : 3;
        await tester.tapAt(tester.getCenter(find.text('${end + 1}')));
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
        await tester.tapAt(tester.getCenter(find.text('2')));
        await tester.pump();
        expect(find.text('Page 1'), findsOneWidget);
        expect(find.text('Details'), findsNothing);
      },
    );
  }
}
