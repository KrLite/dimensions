import 'package:flutter/widgets.dart';
import 'package:prism_ui/prism_ui.dart';

// Prism's alert and anchored popup routes have their own fixed scale clocks.
Future<T?> showAppDialog<T>({
  required BuildContext context,
  required Widget child,
  bool dismissible = true,
}) {
  final fade = Motion.fadesOnly(context);
  if (!fade && !context.disableAnimations) {
    return showFloatingDialog<T>(
      context: context,
      child: child,
      dismissible: dismissible,
    );
  }
  return showGeneralDialog<T>(
    context: context,
    useRootNavigator: false,
    barrierColor: context.colorScheme.alertScrim,
    barrierDismissible: dismissible,
    barrierLabel: dismissible ? UiLocalizations.of(context).close : null,
    transitionDuration: fade
        ? const Duration(milliseconds: 100)
        : Duration.zero,
    pageBuilder: (context, _, _) => SafeArea(
      child: SurfaceScope(
        level: SurfaceLevel.floatingOf(context.colorScheme),
        child: child,
      ),
    ),
  );
}

class SelectionMenuRoute<T> extends AnchoredPopupRoute<T> {
  SelectionMenuRoute({
    required super.builder,
    required super.anchorOf,
    required super.barrierLabel,
    required this.instant,
    super.placement,
  });
  final bool instant;

  @override
  Duration get transitionDuration =>
      instant ? Duration.zero : super.transitionDuration;
  @override
  Duration get reverseTransitionDuration =>
      instant ? Duration.zero : super.reverseTransitionDuration;
}

Widget appPopup({
  required BuildContext context,
  required String label,
  required Widget Function(VoidCallback) targetBuilder,
  required WidgetBuilder popupBuilder,
  PopupPlacement placement = PopupPlacement.overAnchorEnd,
  bool bare = false,
}) {
  if (!Motion.fadesOnly(context) && !context.disableAnimations) {
    return PopupAnchor(
      bare: bare,
      placement: placement,
      targetBuilder: targetBuilder,
      popupBuilder: popupBuilder,
    );
  }
  return Builder(
    builder: (anchor) => targetBuilder(() {
      final box = anchor.findRenderObject()! as RenderBox;
      final bounds = box.localToGlobal(Offset.zero) & box.size;
      Navigator.of(anchor).push(
        SelectionMenuRoute<void>(
          instant: true,
          placement: placement,
          anchorOf: () => bounds,
          barrierLabel: label,
          builder: popupBuilder,
        ),
      );
    }),
  );
}

class AppActivity extends StatelessWidget {
  const AppActivity({super.key, this.size, this.semanticLabel}) : page = false;
  const AppActivity.page({super.key})
    : page = true,
      size = null,
      semanticLabel = null;
  final bool page;
  final double? size;
  final String? semanticLabel;

  @override
  Widget build(BuildContext context) => TickerMode(
    enabled: !Motion.fadesOnly(context) && !context.disableAnimations,
    child: page
        ? const ActivityIndicator.page()
        : ActivityIndicator(size: size, semanticLabel: semanticLabel),
  );
}

/// Full motion uses Prism timings. Reduced motion disables spatial transitions
/// through MediaQuery but permits short fades. Off skips both, including when
/// the platform requests no animations. Never gate completion on a ticker.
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
