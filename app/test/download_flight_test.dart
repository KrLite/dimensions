import 'package:dimensions/download_flight.dart';
import 'package:dimensions/motion.dart';
import 'package:dimensions/pack_results.dart' show downloadGlyph;
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:prism_ui/icons/icons.dart';

void main() {
  final source = GlobalKey();
  final target = GlobalKey();
  final flight = find.byWidgetPredicate(
    (widget) => widget is GlyphIcon && widget.glyph == downloadGlyph,
  );

  Widget scene({
    bool dialog = true,
    bool downloads = true,
    bool reduced = false,
    bool disabled = false,
    VoidCallback? onTap,
  }) => Directionality(
    textDirection: TextDirection.ltr,
    child: MediaQuery(
      data: MediaQueryData(disableAnimations: disabled),
      child: Motion(
        reduced: reduced,
        child: Padding(
          padding: const EdgeInsets.only(left: 70, top: 30),
          child: Overlay.wrap(
            child: GestureDetector(
              behavior: HitTestBehavior.opaque,
              onTap: onTap,
              child: Stack(
                children: [
                  if (downloads)
                    Positioned(
                      left: 60,
                      top: 70,
                      child: SizedBox.square(key: target, dimension: 20),
                    ),
                  if (dialog)
                    Overlay.wrap(
                      child: Center(
                        child: SizedBox(key: source, width: 120, height: 40),
                      ),
                    ),
                ],
              ),
            ),
          ),
        ),
      ),
    ),
  );

  void launch(WidgetTester tester) => flyToDownloads(
    source.currentContext!,
    source: tester.getRect(find.byKey(source)),
    target: target,
  );

  testWidgets('flies above the closing dialog without intercepting taps', (
    tester,
  ) async {
    await tester.pumpWidget(scene());
    final start = tester.getCenter(find.byKey(source));
    final end = tester.getCenter(find.byKey(target));
    launch(tester);
    var tapped = false;
    await tester.pumpWidget(scene(dialog: false, onTap: () => tapped = true));
    expect(tester.getCenter(flight), start);

    await tester.pump(const Duration(milliseconds: 150));
    final point = tester.getCenter(flight);
    expect(point.dx, inExclusiveRange(end.dx, start.dx));
    final t = (point.dx - start.dx) / (end.dx - start.dx);
    expect(point.dy, lessThan(Offset.lerp(start, end, t)!.dy));
    await tester.tapAt(point);
    expect(tapped, isTrue);

    await tester.pump(const Duration(milliseconds: 200));
    expect((tester.getCenter(flight) - end).distance, lessThan(5));
    await tester.pumpAndSettle();
    expect(flight, findsNothing);
  });

  testWidgets('skips reduced motion and disabled animations independently', (
    tester,
  ) async {
    for (final reduced in [true, false]) {
      await tester.pumpWidget(scene(reduced: reduced, disabled: !reduced));
      launch(tester);
      await tester.pump();
      expect(flight, findsNothing);
    }
  });

  testWidgets('cancels when the destination disappears and skips stale ends', (
    tester,
  ) async {
    await tester.pumpWidget(scene());
    final context = source.currentContext!;
    final rect = tester.getRect(find.byKey(source));
    void install() => flyToDownloads(context, source: rect, target: target);
    install();
    await tester.pump();
    expect(flight, findsOneWidget);
    await tester.pumpWidget(scene(downloads: false));
    await tester.pump(const Duration(milliseconds: 16));
    await tester.pump();
    expect(flight, findsNothing);
    launch(tester);
    await tester.pump();
    expect(flight, findsNothing);

    await tester.pumpWidget(scene(dialog: false));
    install();
    await tester.pump();
    expect(flight, findsNothing);
  });

  testWidgets('tearing down the root overlay cancels an active flight', (
    tester,
  ) async {
    await tester.pumpWidget(scene());
    launch(tester);
    await tester.pump();
    expect(flight, findsOneWidget);
    await tester.pumpWidget(const SizedBox());
    await tester.pump();
    expect(tester.binding.transientCallbackCount, 0);
  });
}
