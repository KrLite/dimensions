import 'package:flutter/widgets.dart';
import 'package:prism_ui/prism_ui.dart';

/// AnchoredPopupRoute stops painting its moving surface at the last frame.
/// Custom menu content must take over with the same geometry, fill and shadow.
class MenuSurface extends StatelessWidget {
  const MenuSurface({super.key, required this.child});
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final colors = context.colorScheme;
    if (LiquidGlassScope.of(context)) {
      return LiquidGlass(
        style: LiquidGlassStyle.menu(colors),
        borderRadius: AppRadius.xl,
        shadows: menuShadows(colors),
        child: ClipRSuperellipse(
          borderRadius: AppRadius.xl,
          child: Surface.transparent(child: child),
        ),
      );
    }
    return DecoratedBox(
      decoration: ShapeDecoration(
        shape: AppShape.xl,
        shadows: menuShadows(colors),
      ),
      child: Surface(
        shape: AppShape.xl,
        color: SurfaceLevel.floatingOf(colors).colorOf(colors),
        clipBehavior: Clip.antiAlias,
        child: child,
      ),
    );
  }
}
