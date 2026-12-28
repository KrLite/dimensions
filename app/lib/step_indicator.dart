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
          // The capsule takes its own width. Split the remaining track equally
          // between neighbours, not around the centre of the sheet.
          final pitch = (width - capsule) / (count - 1);
          double position(int i) =>
              i * pitch + (i > current ? capsule - dot : 0);
          double diameter(int i) => i == current ? capsule : dot;
          const curve = Curves.easeInOutCubic;
          return Stack(
            alignment: Alignment.centerLeft,
            children: [
              for (var i = 0; i < count - 1; i++)
                AnimatedPositioned(
                  key: ValueKey('track$i'),
                  duration: duration,
                  curve: curve,
                  left: position(i) + diameter(i),
                  width: pitch - dot,
                  height: 8,
                  child: TweenAnimationBuilder<double>(
                    tween: Tween(end: i < current ? 1 : 0),
                    duration: duration,
                    curve: curve,
                    builder: (_, fraction, _) => CustomPaint(
                      painter: _Track(
                        fraction,
                        colors.primary,
                        colors.outlineVariant,
                      ),
                    ),
                  ),
                ),
              for (var i = 0; i < count; i++)
                AnimatedPositioned(
                  key: ValueKey(i),
                  duration: duration,
                  curve: curve,
                  left: position(i),
                  width: diameter(i),
                  height: dot,
                  child: _Step(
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
                ),
            ],
          );
        },
      ),
    );
  }
}

class _Step extends StatelessWidget {
  const _Step({
    required this.label,
    required this.index,
    required this.current,
    required this.count,
    required this.duration,
    required this.style,
    required this.onPressed,
  });
  final String label;
  final int index, current, count;
  final Duration duration;
  final TextStyle style;
  final VoidCallback? onPressed;

  @override
  Widget build(BuildContext context) {
    final colors = context.colorScheme;
    final reached = index <= current;
    final active = current == index;
    final number = index + 1;
    final child = AnimatedContainer(
      duration: duration,
      curve: Curves.easeOutCubic,
      decoration: BoxDecoration(
        color: reached ? colors.primary : colors.surfaceContainerHighest,
        borderRadius: BorderRadius.circular(reached ? 18 : 9),
      ),
      alignment: Alignment.center,
      child: AnimatedSwitcher(
        duration: duration ~/ 2,
        child: FittedBox(
          key: ValueKey(active),
          fit: BoxFit.scaleDown,
          child: Text(
            active ? label : '$number',
            maxLines: 1,
            style: style.copyWith(
              color: reached ? colors.onPrimary : colors.onSurfaceVariant,
            ),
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
      child: Tooltip(
        message: active ? '' : label,
        child: PressSurface(
          onPressed: onPressed,
          inert: onPressed == null,
          shape: AppShape.full,
          fill: const Color(0x00000000),
          ringColor: colors.onSurface,
          child: child,
        ),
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
    final available = size.width - end - 2 * inset;
    if (available >= 0) {
      final steps = (available / spacing).floor();
      final start = end + inset + (available - steps * spacing) / 2;
      for (var i = 0; i <= steps; i++) {
        canvas.drawCircle(Offset(start + i * spacing, y), radius, paint);
      }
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
