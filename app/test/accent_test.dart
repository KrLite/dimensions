import 'package:dimensions/accent.dart';
import 'package:dimensions/app_material.dart';
import 'package:dimensions/app_theme.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('desktop material defaults and unsupported platform fallback', () {
    expect(AppMaterial.forPlatform(TargetPlatform.macOS), AppMaterial.ultra);
    expect(AppMaterial.forPlatform(TargetPlatform.windows), AppMaterial.fluent);
    expect(AppMaterial.forPlatform(TargetPlatform.linux), AppMaterial.solid);
    expect(AppMaterial.forPlatform(TargetPlatform.android), AppMaterial.solid);
  });

  for (final brightness in Brightness.values) {
    test(
      'Solid keeps neutral layers and colored actions in ${brightness.name}',
      () {
        final blue = accentAt(Accent.blue.hue!);
        final solid = appTheme(
          brightness,
          material: AppMaterial.solid,
        ).colorScheme;
        final custom = appTheme(
          brightness,
          material: AppMaterial.solid,
          seed: blue,
        ).colorScheme;
        final fluent = appTheme(
          brightness,
          material: AppMaterial.fluent,
        ).colorScheme;
        expect(custom.primary, isNot(solid.primary));
        expect(custom.surfaceContainer, solid.surfaceContainer);
        expect(fluent.surfaceContainer, isNot(solid.surfaceContainer));
        expect(fluent.surfaceContainer.a, 1);
        for (final color in [
          custom.surface,
          custom.surfaceBright,
          custom.surfaceContainerLowest,
          custom.surfaceContainerLow,
          custom.surfaceContainer,
          custom.surfaceContainerHigh,
          custom.surfaceContainerHighest,
          custom.secondaryContainer,
          custom.onSurface,
          custom.onSurfaceVariant,
          custom.outline,
          custom.outlineVariant,
        ]) {
          expect(color.a, 1);
          expect(color.r, color.g);
          expect(color.g, color.b);
        }
      },
    );
  }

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
