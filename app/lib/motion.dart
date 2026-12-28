import 'package:flutter/widgets.dart';
import 'package:prism_ui/prism_ui.dart';

class Motion extends InheritedWidget {
  const Motion({super.key, required this.reduced, required super.child});
  final bool reduced;

  static bool fadesOnly(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<Motion>()?.reduced ?? false;

  @override
  bool updateShouldNotify(Motion oldWidget) => reduced != oldWidget.reduced;
}

class MotionSize extends StatelessWidget {
  const MotionSize({
    super.key,
    required this.duration,
    required this.child,
    this.curve = Curves.easeOutCubic,
  });
  final Duration duration;
  final Widget child;
  final Curve curve;

  // A zero-duration AnimatedSize completes during layout and marks itself
  // dirty before performLayout has returned. Skip the render object instead.
  @override
  Widget build(BuildContext context) => context.disableAnimations
      ? child
      : AnimatedSize(
          duration: duration,
          curve: curve,
          alignment: Alignment.topCenter,
          child: child,
        );
}
