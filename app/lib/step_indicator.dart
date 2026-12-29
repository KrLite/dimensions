import 'dart:math' as math;

import 'package:flutter/widgets.dart';
import 'package:prism_ui/prism_ui.dart';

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
          // The last node always represents instance details. Split its
          // incoming track in two when the optional loader version appears.
          return TweenAnimationBuilder<double>(
            tween: Tween(end: count.toDouble()),
            duration: duration,
            curve: Curves.easeInOutCubic,
            builder: (context, length, _) {
              final slots = math.max(count, length.ceil());
              final reveal = (length - slots + 1).clamp(0.0, 1.0);
              final children = <Widget>[];
              for (var slot = 0; slot < slots; slot++) {
                final last = slot == slots - 1;
                final extra = slot == slots - 2;
                final i = last ? count - 1 : slot;
                final leaving = !last && i == count - 1;
                final id = last ? -1 : slot;
                if (slot > 0) {
                  children.add(
                    Expanded(
                      key: ValueKey(('line', id)),
                      flex: last || extra ? (500 * (1 + reveal)).round() : 1000,
                      child: TweenAnimationBuilder<double>(
                        tween: Tween(end: !leaving && i <= current ? 1 : 0),
                        duration: duration,
                        curve: Curves.easeInOutCubic,
                        builder: (_, fraction, _) => CustomPaint(
                          size: const Size.fromHeight(8),
                          painter: _Track(
                            extra ? fraction * reveal : fraction,
                            colors.primary,
                            colors.outlineVariant,
                          ),
                        ),
                      ),
                    ),
                  );
                }
                final step = _Step(
                  dot: dot,
                  capsule: capsule,
                  label: leaving ? '' : labels[i],
                  index: i,
                  count: count,
                  number: last && slots > count && reveal > .5 ? slots : i + 1,
                  current: leaving ? i - 1 : current,
                  duration: duration,
                  style: style,
                  onPressed: i < current && onBack != null
                      ? () => onBack!(i)
                      : null,
                );
                final progress = extra ? reveal : 1.0;
                children.add(
                  ExcludeSemantics(
                    key: ValueKey(id),
                    excluding: leaving,
                    child: ClipRect(
                      clipBehavior: progress == 1 ? Clip.none : Clip.hardEdge,
                      child: Align(
                        widthFactor: progress,
                        child: Opacity(
                          opacity: leaving
                              ? (2 * progress - 1).clamp(0.0, 1.0)
                              : progress,
                          child: step,
                        ),
                      ),
                    ),
                  ),
                );
              }
              return Row(children: children);
            },
          );
        },
      ),
    );
  }
}

class _Step extends StatelessWidget {
  const _Step({
    required this.dot,
    required this.capsule,
    required this.label,
    required this.index,
    required this.current,
    required this.count,
    required this.number,
    required this.duration,
    required this.style,
    required this.onPressed,
  });
  final String label;
  final double dot, capsule;
  final int index, current, count, number;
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
    final child = AnimatedContainer(
      width: active ? capsule : dot,
      height: dot,
      duration: duration,
      curve: Curves.easeInOutCubic,
      decoration: BoxDecoration(
        color: reached ? colors.primary : colors.surfaceContainerHighest,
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
                key: ValueKey(number),
                maxLines: 1,
                style: style.copyWith(
                  color: reached ? colors.onPrimary : colors.onSurfaceVariant,
                ),
              ),
      ),
    );
    return Semantics(
      label: t.common.stepProgress(
        number: index + 1,
        count: count,
        label: label,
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
