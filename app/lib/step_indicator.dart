import 'dart:math' as math;

import 'package:flutter/widgets.dart';
import 'package:prism_ui/prism_ui.dart';

import 'selection.dart';
import 'strings.dart';

class StepIndicator extends StatelessWidget {
  const StepIndicator({
    super.key,
    required this.labels,
    required this.current,
    required this.onBack,
  }) : assert(current >= 0 && current < labels.length);

  final List<String> labels;
  final int current;
  final ValueChanged<int>? onBack;

  @override
  Widget build(BuildContext context) {
    final colors = context.colorScheme;
    final duration = context.motionDuration(const Duration(milliseconds: 280));
    final style = AppTextStyle.headline.of(context);
    final title = labels[current];
    final naturalWidth =
        TextPainter.computeWidth(
          text: TextSpan(text: title, style: style),
          textDirection: Directionality.of(context),
          textScaler: MediaQuery.textScalerOf(context),
        ).ceilToDouble() +
        28;
    final count = labels.length;
    return SizedBox(
      height: 36,
      child: LayoutBuilder(
        builder: (context, box) {
          final width = box.maxWidth;
          if (width <= 0) return const SizedBox.shrink();
          final dot = math.min(32.0, width / (count + 3));
          final capsule = math.min(
            naturalWidth,
            width - (count - 1) * (dot + math.min(14.0, dot / 3)),
          );
          // The sheet is already animating its width. Flex the tracks at the
          // current width instead of retargeting every node on every frame.
          return Row(
            children: [
              for (var i = 0; i < count; i++) ...[
                if (i > 0)
                  Expanded(
                    child: TweenAnimationBuilder<double>(
                      tween: Tween(end: i <= current ? 1 : 0),
                      duration: duration,
                      curve: Curves.easeInOutCubic,
                      builder: (_, fraction, _) => CustomPaint(
                        size: const Size.fromHeight(8),
                        painter: _Track(
                          fraction,
                          colors.primary,
                          colors.outlineVariant,
                        ),
                      ),
                    ),
                  ),
                _Step(
                  key: ValueKey(i),
                  dot: dot,
                  capsule: capsule,
                  label: labels[i],
                  index: i,
                  count: count,
                  current: current,
                  duration: duration,
                  style: style,
                  onPressed: i < current && onBack != null
                      ? () => onBack!(i)
                      : null,
                ),
              ],
            ],
          );
        },
      ),
    );
  }
}

class _Step extends StatelessWidget {
  const _Step({
    super.key,
    required this.dot,
    required this.capsule,
    required this.label,
    required this.index,
    required this.current,
    required this.count,
    required this.duration,
    required this.style,
    required this.onPressed,
  });
  final String label;
  final double dot, capsule;
  final int index, current, count;
  final Duration duration;
  final TextStyle style;
  final VoidCallback? onPressed;

  // Clear the title before contraction and wait for the available width on
  // expansion. A digit can remain visible through the middle of the morph.
  static Widget _fade(Widget child, Animation<double> animation) {
    final title = child.key == const ValueKey(true);
    return FadeTransition(
      opacity: animation.drive(
        CurveTween(
          curve: title
              ? const Interval(.73, 1, curve: Curves.easeInOut)
              : const Interval(.28, .62, curve: Curves.easeInOut),
        ),
      ),
      child: child,
    );
  }

  @override
  Widget build(BuildContext context) {
    final colors = context.colorScheme;
    final reached = index <= current;
    final active = current == index;
    final number = index + 1;
    final child = AnimatedContainer(
      width: active ? capsule : dot,
      height: dot,
      duration: duration,
      curve: Curves.easeInOutCubic,
      decoration: BoxDecoration(
        color: colors.choiceFill(reached, solid: true),
        borderRadius: BorderRadius.circular(reached ? 18 : 9),
      ),
      alignment: Alignment.center,
      child: AnimatedSwitcher(
        duration: duration,
        transitionBuilder: _fade,
        child: active
            ? OverflowBox(
                key: const ValueKey(true),
                minWidth: 0,
                maxWidth: math.max(0, capsule - 16),
                child: Text(
                  label,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: style.copyWith(color: colors.onPrimary),
                ),
              )
            : Text(
                '$number',
                key: const ValueKey(false),
                maxLines: 1,
                style: style.copyWith(
                  color: reached
                      ? colors.onPrimary
                      : colors.onSecondaryContainer,
                ),
              ),
      ),
    );
    return Semantics(
      label: tr(
        'Step $number of $count, $label',
        '第 $number 步，共 $count 步，$label',
      ),
      liveRegion: active,
      header: active,
      button: onPressed != null,
      onTap: onPressed,
      excludeSemantics: true,
      // Tooltip elides its subtree for an empty message. Keep the animated
      // surface mounted when the step changes between a title and a button.
      child: Stack(
        children: [
          child,
          if (!active)
            Positioned.fill(
              child: Tooltip(
                message: label,
                child: PressSurface(
                  onPressed: onPressed,
                  inert: onPressed == null,
                  shape: AppShape.full,
                  fill: const Color(0x00000000),
                  ringColor: colors.onSurface,
                  child: const SizedBox.expand(),
                ),
              ),
            ),
        ],
      ),
    );
  }
}

class _Track extends CustomPainter {
  const _Track(this.fraction, this.active, this.pending);
  final double fraction;
  final Color active, pending;

  @override
  void paint(Canvas canvas, Size size) {
    final paint = Paint()..color = pending;
    final y = size.height / 2;
    final end = size.width * fraction;
    const radius = 2.5, inset = radius + 5, spacing = 11.0;
    for (double x = inset; x <= size.width - inset; x += spacing) {
      if (x >= end + inset) canvas.drawCircle(Offset(x, y), radius, paint);
    }
    if (end > 0) {
      canvas.drawLine(
        Offset(0, y),
        Offset(end, y),
        paint
          ..strokeCap = StrokeCap.round
          ..color = active
          ..strokeWidth = 6,
      );
    }
  }

  @override
  bool shouldRepaint(_Track oldDelegate) =>
      fraction != oldDelegate.fraction ||
      active != oldDelegate.active ||
      pending != oldDelegate.pending;
}
