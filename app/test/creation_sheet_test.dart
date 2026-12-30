import 'package:dimensions/identity.dart';
import 'package:dimensions/motion.dart';
import 'package:dimensions/step_indicator.dart';
import 'package:dimensions/strings.dart';
import 'package:flutter/widgets.dart';

import 'dart:math' as math;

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
    double opacityOf(Finder text) {
      final ancestors = find.ancestor(
        of: text,
        matching: find.byWidgetPredicate((_) => true),
      );
      return tester.widgetList<Widget>(ancestors).fold(1.0, (opacity, widget) {
        if (widget is Opacity) return opacity * widget.opacity;
        if (widget is FadeTransition) return opacity * widget.opacity.value;
        return opacity;
      });
    }

    expect(
      math.min(opacityOf(find.text('4')), opacityOf(find.text('5'))),
      closeTo(0, .001),
    );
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

  testWidgets('Loader insertion is a fitted, continuous reversible morph', (
    tester,
  ) async {
    var extra = false;
    late StateSetter change;
    await tester.pumpWidget(
      PrismApp(
        localizationsDelegates: const [PrismStrings()],
        home: Center(
          child: SizedBox(
            width: 300,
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
    final rail = find.byType(StepIndicator);
    final originalSecond = tester.getCenter(find.text('2')).dx;
    final originalLast = tester.getCenter(find.text('4')).dx;

    change(() => extra = true);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 70));
    final beforeReverse = tester.getCenter(find.text('2')).dx;
    expect(beforeReverse, lessThan(originalSecond));
    expect(tester.getCenter(find.text('5')).dx, closeTo(originalLast, .1));
    change(() => extra = false);
    await tester.pump();
    expect(tester.getCenter(find.text('2')).dx, closeTo(beforeReverse, .1));

    var previous = beforeReverse;
    for (var frame = 0; frame < 5; frame++) {
      await tester.pump(const Duration(milliseconds: 40));
      final current = tester.getCenter(find.text('2')).dx;
      // Subpixel rounding may move an existing digit by less than a twentieth
      // of a pixel while the direction reverses, but there is no held frame.
      expect(current, greaterThanOrEqualTo(previous - .05));
      previous = current;
    }
    await tester.pumpAndSettle();
    expect(tester.getCenter(find.text('2')).dx, closeTo(originalSecond, .1));
    final endpoint = tester.getRect(rail);
    await tester.pump(const Duration(milliseconds: 40));
    expect(tester.getRect(rail), endpoint);

    change(() => extra = true);
    await tester.pump();
    final titleOpacity = find.byKey(
      const ValueKey(('title-opacity', 'Fabric version')),
    );
    for (var frame = 0; frame < 9; frame++) {
      await tester.pump(const Duration(milliseconds: 16));
      expect(tester.widget<Opacity>(titleOpacity).opacity, 0);
    }
    await tester.pump(const Duration(milliseconds: 96));
    expect(
      tester.widget<Opacity>(titleOpacity).opacity,
      inOpenClosedRange(0, 1),
    );
    final pill = find.ancestor(
      of: find.text('Fabric version'),
      matching: find.byType(AnimatedContainer),
    );
    final details = find.ancestor(
      of: find.text('5'),
      matching: find.byType(AnimatedContainer),
    );
    expect(pill, findsOneWidget);
    expect(details, findsOneWidget);
    expect(
      tester.widget<AnimatedContainer>(pill).clipBehavior,
      isNot(Clip.none),
    );
    expect(
      tester.getRect(pill).right,
      lessThanOrEqualTo(tester.getRect(details).left),
    );
    expect(
      tester.getRect(pill).left,
      greaterThanOrEqualTo(tester.getRect(rail).left),
    );
  });

  testWidgets('Sheet and rail contract on every shared animation frame', (
    tester,
  ) async {
    var fabric = true;
    late StateSetter change;
    await tester.pumpWidget(
      PrismApp(
        localizationsDelegates: const [PrismStrings()],
        home: StatefulBuilder(
          builder: (_, setState) {
            change = setState;
            return CreationSheet(
              step: fabric ? 2 : 3,
              labels: [
                'New',
                'Game',
                'Loader',
                if (fabric) 'Fabric version',
                'Details',
              ],
              onBack: (_) {},
              child: SizedBox(height: fabric ? 380 : 180),
            );
          },
        ),
      ),
    );
    await tester.pumpAndSettle();
    final rail = find.byType(StepIndicator);
    final surface = find
        .descendant(
          of: find.byType(CreationSheet),
          matching: find.byType(Surface),
        )
        .first;
    var x = tester.getCenter(find.text('2')).dx;
    var height = tester.getSize(surface).height;
    change(() => fabric = false);
    await tester.pump();
    for (var frame = 0; frame < 6; frame++) {
      await tester.pump(const Duration(milliseconds: 40));
      final nextX = tester.getCenter(find.text('2')).dx;
      final nextHeight = tester.getSize(surface).height;
      expect(nextX, greaterThan(x));
      expect(nextHeight, lessThan(height));
      expect(
        tester.getCenter(find.text('4')).dx,
        lessThanOrEqualTo(tester.getRect(rail).right),
      );
      final tracks = tester
          .widgetList<CustomPaint>(
            find.descendant(of: rail, matching: find.byType(CustomPaint)),
          )
          .map((paint) => (paint.painter as dynamic).fraction as double)
          .toList();
      expect(tracks, hasLength(4));
      // The right half cannot begin until the left half reaches the
      // disappearing loader pill, otherwise a detached thick line flashes.
      if (tracks.last > 0) expect(tracks[tracks.length - 2], 1);
      x = nextX;
      height = nextHeight;
    }
    await tester.pumpAndSettle();
    final settled = tester.getSize(surface);
    await tester.pump(const Duration(milliseconds: 40));
    expect(tester.getSize(surface), settled);
  });

  testWidgets('Reduced and disabled motion keep loader geometry complete', (
    tester,
  ) async {
    for (final mode in ['reduced', 'off']) {
      var extra = false;
      late StateSetter change;
      await tester.pumpWidget(
        PrismApp(
          localizationsDelegates: const [PrismStrings()],
          home: MediaQuery(
            data: MediaQueryData(disableAnimations: mode == 'off'),
            child: Motion(
              reduced: mode == 'reduced',
              child: StatefulBuilder(
                builder: (_, setState) {
                  change = setState;
                  return StepIndicator(
                    labels: [
                      'New',
                      'Game',
                      'Loader',
                      if (extra) 'Fabric',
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
      change(() => extra = true);
      await tester.pump();
      if (mode == 'reduced') {
        expect(find.text('Fabric'), findsOneWidget);
        await tester.pump(const Duration(milliseconds: 50));
        expect(find.text('4'), findsOneWidget);
        await tester.pump(const Duration(milliseconds: 50));
      }
      await tester.pumpAndSettle();
      expect(find.text('Fabric'), findsOneWidget);
      expect(find.text('5'), findsOneWidget);
    }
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
