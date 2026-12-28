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
          final sides = current == 0 || current == count - 1
              ? count - 1
              : 2 * math.max(current, count - current - 1);
          final dot = math.min(32.0, width / (sides + 3));
          final pitch = math.min(50.0, (width - dot * 2) / sides);
          final capsule = math.min(naturalWidth, width - sides * pitch);
          final start = current == 0
              ? 0.0
              : current == count - 1
              ? width - capsule
              : (width - capsule) / 2;
          double position(int index) {
            if (index == current) return start;
            if (index < current) return index * start / current;
            return width -
                dot -
                (count - 1 - index) *
                    (width - start - capsule) /
                    (count - 1 - current);
          }

          const curve = Curves.easeInOutCubic;
          return Stack(
            alignment: Alignment.centerLeft,
            children: [
              Positioned.fill(
                left: dot / 2,
                right: dot / 2,
                child: TweenAnimationBuilder<double>(
                  tween: Tween(
                    end: (start + capsule / 2 - dot / 2) / (width - dot),
                  ),
                  curve: curve,
                  duration: duration,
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
                  width: i == current ? capsule : dot,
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
    final paint = Paint()
      ..strokeCap = StrokeCap.round
      ..strokeWidth = 4
      ..color = pending;
    final y = size.height / 2;
    final end = size.width * fraction;
    for (double x = 0; x < size.width; x += 15) {
      if (x + 7 > end) canvas.drawLine(Offset(x, y), Offset(x + 7, y), paint);
    }
    canvas.drawLine(
      Offset(0, y),
      Offset(end, y),
      paint
        ..color = active
        ..strokeWidth = 6,
    );
  }

  @override
  bool shouldRepaint(_Track oldDelegate) =>
      fraction != oldDelegate.fraction ||
      active != oldDelegate.active ||
      pending != oldDelegate.pending;
}
