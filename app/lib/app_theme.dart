import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:prism_ui/prism_ui.dart';

import 'accent.dart';
import 'app_material.dart';

ThemeData appTheme(
  Brightness brightness, {
  Color seed = dimensionsPurple,
  AppMaterial? material,
}) {
  final style = material ?? AppMaterial.forPlatform(defaultTargetPlatform);
  final colors = seededColorScheme(seedColor: seed, brightness: brightness);
  // Prism's dark tone floor can leave white labels just below 4.5:1.
  // Pick the higher-contrast of the two neutral inks at the crossover.
  final primaryInk = colors.primary.computeLuminance() > .179
      ? Colors.black
      : Colors.white;
  if (style == AppMaterial.ultra) {
    return ThemeData(colorScheme: colors.copyWith(onPrimary: primaryInk));
  }

  // Fluent's opaque fallback picks up a little of the accent, like Mica.
  // Solid keeps the entire elevation ramp neutral, even during hue previews.
  final dark = brightness == Brightness.dark;
  Color gray(int light, int night) {
    final value = dark ? night : light;
    return Color.fromARGB(255, value, value, value);
  }

  Color layer(int light, int night) {
    final base = gray(light, night);
    return style == AppMaterial.fluent
        ? Color.lerp(base, colors.primary, dark ? .08 : .045)!
        : base;
  }

  return ThemeData(
    colorScheme: colors.copyWith(
      onPrimary: primaryInk,
      surface: layer(250, 28),
      surfaceBright: layer(255, 68),
      surfaceContainerLowest: layer(255, 20),
      surfaceContainerLow: layer(247, 34),
      surfaceContainer: layer(242, 40),
      surfaceContainerHigh: layer(235, 50),
      surfaceContainerHighest: layer(226, 61),
      onSurface: gray(28, 245),
      onSurfaceVariant: gray(70, 202),
      outline: gray(116, 144),
      outlineVariant: gray(199, 73),
      secondaryContainer: layer(228, 60),
      onSecondaryContainer: gray(35, 236),
    ),
  );
}

/// Keep nested actions, progress, hover and focus rings in the error palette.
class ErrorPalette extends StatelessWidget {
  const ErrorPalette({super.key, required this.child, this.enabled = true});
  final bool enabled;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final ink = colors.onErrorContainer;
    return Theme(
      data: !enabled
          ? theme
          : theme.copyWith(
              colorScheme: colors.copyWith(
                primary: ink,
                onPrimary: colors.errorContainer,
                primaryContainer: colors.errorContainer,
                onPrimaryContainer: ink,
                secondaryContainer: ink.withValues(alpha: .10),
                onSecondaryContainer: ink,
                onSurface: ink,
                onSurfaceVariant: ink,
              ),
            ),
      child: child,
    );
  }
}
