import 'package:dimensions/accent.dart';
import 'package:dimensions/app_theme.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('custom hue runs through every preset with legible controls', () {
    expect(accentAt(Accent.purple.hue!).toARGB32(), 0xff7c3cf4);
    expect(accentAt(360), accentAt(0));
    final colors = Accent.values
        .where((a) => a.hue != null)
        .map((a) => accentAt(a.hue!))
        .toSet();
    expect(colors, hasLength(7));
    double contrast(Color a, Color b) {
      final ratio = (a.computeLuminance() + .05) / (b.computeLuminance() + .05);
      return ratio >= 1 ? ratio : 1 / ratio;
    }

    for (var hue = 0; hue <= 360; hue++) {
      final seed = accentAt(hue);
      expect(
        contrast(seed, const Color(0xffffffff)),
        greaterThanOrEqualTo(4.5),
        reason: 'check at $hue',
      );
      for (final brightness in Brightness.values) {
        final c = appTheme(brightness, seed: seed).colorScheme;
        final where = '$brightness, $hue';
        expect(
          contrast(c.primary, c.onPrimary),
          greaterThanOrEqualTo(4.5),
          reason: where,
        );
        expect(
          contrast(c.primaryContainer, c.onPrimaryContainer),
          greaterThanOrEqualTo(4.5),
          reason: where,
        );
        expect(
          contrast(c.primary, c.surface),
          greaterThanOrEqualTo(3),
          reason: where,
        );
      }
    }
  });
}
