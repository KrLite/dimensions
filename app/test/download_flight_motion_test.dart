import 'package:dimensions/download_flight.dart';
import 'package:dimensions/motion.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:prism_ui/icons/icons.dart';

void main() {
  for (final mode in ['reduced', 'off']) {
    testWidgets('switching to $mode removes a flight already in the overlay', (
      tester,
    ) async {
      final target = GlobalKey();
      final overlay = Overlay.wrap(
        child: Align(
          alignment: Alignment.topLeft,
          child: SizedBox.square(key: target, dimension: 20),
        ),
      );
      Widget scene(String motion) => Directionality(
        textDirection: TextDirection.ltr,
        child: MediaQuery(
          data: MediaQueryData(disableAnimations: motion == 'off'),
          child: Motion(reduced: motion == 'reduced', child: overlay),
        ),
      );

      await tester.pumpWidget(scene('full'));
      flyToDownloads(
        target.currentContext!,
        source: const Rect.fromLTWH(400, 300, 40, 40),
        target: target,
      );
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 80));
      expect(find.byType(GlyphIcon), findsOneWidget);
      await tester.pumpWidget(scene(mode));
      expect(find.byType(GlyphIcon), findsNothing);
      await tester.pumpWidget(scene('full'));
      await tester.pump(const Duration(milliseconds: 80));
      expect(find.byType(GlyphIcon), findsNothing);
    });
  }
}
