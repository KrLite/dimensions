import 'package:flutter/widgets.dart';
import 'package:prism_ui/prism_ui.dart';

import 'accent.dart';

ThemeData appTheme(Brightness brightness, {Color seed = dimensionsPurple}) {
  final colors = seededColorScheme(seedColor: seed, brightness: brightness);
  // Prism's dark tone floor can leave white labels just below 4.5:1.
  // Pick the higher-contrast of the two neutral inks at the crossover.
  final primaryInk = colors.primary.computeLuminance() > .179
      ? Colors.black
      : Colors.white;
  return ThemeData(colorScheme: colors.copyWith(onPrimary: primaryInk));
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
