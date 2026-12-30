import 'package:flutter/widgets.dart';
import 'package:prism_ui/prism_ui.dart';

enum AppMaterial {
  ultra,
  fluent,
  solid;

  static AppMaterial forPlatform(TargetPlatform platform) => switch (platform) {
    TargetPlatform.macOS => ultra,
    TargetPlatform.windows => fluent,
    _ => solid,
  };

  LiquidGlassQuality? get glass =>
      this == ultra ? LiquidGlassQuality.ultra : null;

  static AppMaterial of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<MaterialScope>()?.material ??
      (LiquidGlassScope.of(context) ? ultra : solid);
}

class MaterialScope extends InheritedWidget {
  const MaterialScope({
    super.key,
    required this.material,
    required super.child,
  });
  final AppMaterial material;

  @override
  bool updateShouldNotify(MaterialScope oldWidget) =>
      material != oldWidget.material;
}

/// Keep the contents mounted when replacing the backdrop of an open pane.
class FloatingPane extends StatelessWidget {
  const FloatingPane({super.key, required this.radius, required this.child})
    : _menu = false;
  const FloatingPane.menu({super.key, required this.child})
    : radius = AppRadius.xl,
      _menu = true;

  final BorderRadius radius;
  final bool _menu;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final colors = context.colorScheme;
    final fluent = !_menu && AppMaterial.of(context) == AppMaterial.fluent;
    final corners = fluent ? AppRadius.md : radius;
    final background = LiquidGlassScope.of(context)
        ? LiquidGlass(
            style: _menu
                ? LiquidGlassStyle.menu(colors)
                : LiquidGlassStyle.regular(colors),
            borderRadius: corners,
            shadows: menuShadows(colors),
          )
        : DecoratedBox(
            decoration: ShapeDecoration(
              color: SurfaceLevel.floatingOf(colors).colorOf(colors),
              shape: RoundedSuperellipseBorder(
                borderRadius: corners,
                side: fluent
                    ? BorderSide(color: colors.onSurface.withValues(alpha: .10))
                    : BorderSide.none,
              ),
              shadows: menuShadows(colors, fluent ? .6 : 1),
            ),
          );
    return Stack(
      fit: StackFit.passthrough,
      clipBehavior: Clip.none,
      children: [
        Positioned.fill(child: background),
        ClipRSuperellipse(borderRadius: corners, child: child),
      ],
    );
  }
}
