import 'dart:math' as math;

import 'package:flutter/widgets.dart';
import 'package:prism_ui/icons/icons.dart';
import 'package:prism_ui/prism_ui.dart';

import 'motion.dart';
import 'pack_results.dart' show downloadGlyph;

Duration _flightDuration(BuildContext context) => Motion.fadesOnly(context)
    ? Duration.zero
    : context.motionDuration(const Duration(milliseconds: 380));

void flyToDownloads(
  BuildContext context, {
  required Rect source,
  required GlobalKey target,
}) {
  if (!context.mounted || source.isEmpty || !source.isFinite) return;
  final duration = _flightDuration(context);
  if (duration == Duration.zero) return;

  final overlay = Overlay.maybeOf(context, rootOverlay: true);
  final root = overlay?.context.findRenderObject();
  final icon = target.currentContext?.findRenderObject();
  if (overlay == null ||
      root is! RenderBox ||
      !root.attached ||
      icon is! RenderBox ||
      !icon.attached ||
      !icon.hasSize) {
    return;
  }

  // The dialog can disappear as soon as we insert the entry.
  final start = root.globalToLocal(source.center);
  final end = MatrixUtils.transformRect(
    icon.getTransformTo(root),
    Offset.zero & icon.size,
  );
  if (!start.isFinite || !end.isFinite || end.isEmpty) return;
  final side = end.shortestSide;
  final inset = Offset(side / 2, side / 2);
  final tint = context.colorScheme.primary;
  late final OverlayEntry entry;
  entry = OverlayEntry(
    builder: (_) => Positioned(
      left: 0,
      top: 0,
      child: _Flight(
        duration: duration,
        start: start - inset,
        end: end.center - inset,
        target: icon,
        onDone: () {
          entry.remove();
          entry.dispose();
        },
        child: IgnorePointer(
          child: ExcludeSemantics(
            child: GlyphIcon(downloadGlyph, size: side, color: tint),
          ),
        ),
      ),
    ),
  );
  overlay.insert(entry);
}

class _Flight extends StatefulWidget {
  const _Flight({
    required this.duration,
    required this.start,
    required this.end,
    required this.target,
    required this.onDone,
    required this.child,
  });

  final Duration duration;
  final Offset start, end;
  final RenderBox target;
  final VoidCallback onDone;
  final Widget child;

  @override
  State<_Flight> createState() => _FlightState();
}

class _FlightState extends State<_Flight> with SingleTickerProviderStateMixin {
  late final _progress = AnimationController(
    vsync: this,
    duration: widget.duration,
  );
  late final _lift = math.min(64.0, (widget.end - widget.start).distance * .16);

  @override
  void initState() {
    super.initState();
    _progress.addListener(() {
      if (widget.target.attached) {
        setState(() {});
      } else {
        _progress.stop();
      }
    });
    _progress.forward().whenCompleteOrCancel(widget.onDone);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_flightDuration(context) == Duration.zero) _progress.stop();
  }

  @override
  void dispose() {
    _progress.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    if (!_progress.isAnimating) return const SizedBox.shrink();
    final time = _progress.value;
    final t = Curves.fastOutSlowIn.transform(time);
    final arc = 4 * t * (1 - t);
    final position = Offset.lerp(widget.start, widget.end, t)!;
    return Transform.translate(
      offset: position.translate(0, -_lift * arc),
      child: Transform.scale(
        scale: 1 + .35 * arc,
        child: Opacity(
          opacity: 1 - const Interval(.8, 1).transform(time),
          child: widget.child,
        ),
      ),
    );
  }
}
