import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:auto_scroll_text/auto_scroll_text.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:prism_ui/prism_ui.dart';

import 'motion.dart';

/// Fades only the edges with more content beyond the viewport.
class FadedScroll extends SingleChildRenderObjectWidget {
  const FadedScroll({super.key, required super.child, this.fadeTop = true})
    : _lineDirection = null;
  final bool fadeTop;

  const FadedScroll._line(
    this._lineDirection, {
    required super.key,
    required super.child,
  }) : fadeTop = true;

  final TextDirection? _lineDirection;

  @override
  SingleChildRenderObjectElement createElement() => _FadeElement(this);

  @override
  RenderObject createRenderObject(BuildContext context) =>
      _RenderFade(_lineDirection);
}

// Scroll updates arrive after layout. Update the mask directly, without
// rebuilding the scroll view or waiting another frame for a state change.
class _FadeElement extends SingleChildRenderObjectElement
    with NotifiableElementMixin {
  _FadeElement(super.widget);

  @override
  bool onNotification(Notification notification) {
    final fade = renderObject as _RenderFade;
    switch (notification) {
      case ScrollMetricsNotification(depth: 0, :final metrics, :final context):
        fade.update(
          metrics,
          (widget as FadedScroll).fadeTop,
          context.findRenderObject(),
        );
      case ScrollUpdateNotification(depth: 0, :final metrics):
        fade.update(metrics, (widget as FadedScroll).fadeTop);
    }
    return false;
  }
}

class _RenderFade extends RenderProxyBox {
  _RenderFade(TextDirection? direction)
    : _vertical = direction == null,
      _start = direction == TextDirection.rtl ? _lineWidth : 0,
      _end = direction == TextDirection.ltr ? _lineWidth : 0;

  static const _lineWidth = 18.0;
  static const _steps = 8;
  static Color _alpha(double t) => Color.fromRGBO(0, 0, 0, t * t * (3 - 2 * t));
  static final _colors = [
    for (var i = 0; i <= _steps; i++) _alpha(i / _steps),
    for (var i = _steps; i >= 0; i--) _alpha(i / _steps),
  ];
  final bool _vertical;
  double get _width => _vertical ? 40 : _lineWidth;
  double _start, _end;
  RenderObject? _source;
  bool _dirty = true;

  void update(ScrollMetrics metrics, bool fadeTop, [RenderObject? source]) {
    if (metrics.axis != (_vertical ? Axis.vertical : Axis.horizontal)) return;
    if (source != null) _source = source;
    final reversed = axisDirectionIsReversed(metrics.axisDirection);
    final before = math.min(_width, metrics.extentBefore);
    final after = math.min(_width, metrics.extentAfter);
    final start = !(fadeTop)
        ? 0.0
        : reversed
        ? after
        : before;
    final end = reversed ? before : after;
    if (start == _start && end == _end) return;
    _start = start;
    _end = end;
    _dirty = true;
    markNeedsPaint();
  }

  @override
  bool get alwaysNeedsCompositing => true;

  @override
  void paint(PaintingContext context, Offset offset) {
    // A drawer can replace its list with an empty state without scrolling.
    if (_source?.attached == false) {
      _source = null;
      _start = _end = 0;
    }
    if (size.isEmpty || (_start == 0 && _end == 0)) {
      layer = null;
      super.paint(context, offset);
      return;
    }
    final mask = (layer ??= ShaderMaskLayer()) as ShaderMaskLayer;
    if (_dirty || mask.maskRect?.size != size) {
      mask.shader = _shader();
      _dirty = false;
    }
    mask.maskRect = offset & size;
    mask.blendMode = BlendMode.dstIn;
    context.pushLayer(mask, super.paint, offset);
  }

  ui.Shader _shader() {
    final length = _vertical ? size.height : size.width;
    final width = math.min(_width, length / 3);
    // Slide each smoothstep ramp out of view as its scroll extent runs out.
    final from = math.min(_start, width) - width;
    final to = length + width - math.min(_end, width);
    final step = width / (to - from) / _steps;
    return ui.Gradient.linear(
      _vertical ? Offset(0, from) : Offset(from, 0),
      _vertical ? Offset(0, to) : Offset(to, 0),
      _colors,
      [
        for (var i = 0; i <= _steps; i++) i * step,
        for (var i = _steps; i >= 0; i--) 1 - i * step,
      ],
    );
  }
}

class FoldFade extends StatelessWidget {
  static final _stops = [
    for (var i = 0; i <= _RenderFade._steps; i++) i / _RenderFade._steps,
  ];
  const FoldFade({super.key, required this.progress, required this.child});
  final Animation<double> progress;
  final Widget child;

  @override
  Widget build(BuildContext context) => ShaderMask(
    blendMode: BlendMode.dstIn,
    shaderCallback: (bounds) {
      final depth = math.min(40.0, bounds.height / 2);
      final start =
          -depth *
          const Interval(
            .72,
            1,
            curve: Curves.easeInOut,
          ).transform(progress.value.clamp(0.0, 1.0));
      return ui.Gradient.linear(
        Offset(0, start),
        Offset(0, start + depth),
        _ramp,
        _stops,
      );
    },
    child: child,
  );

  static final _ramp = _RenderFade._colors
      .take(_RenderFade._steps + 1)
      .toList();
}

class MarqueeLine extends StatelessWidget {
  const MarqueeLine(this.text, {super.key, this.style});

  final String text;
  final TextStyle? style;
  static final _breaks = RegExp(r'\r\n?|[\n\u2028\u2029]');

  @override
  Widget build(BuildContext context) {
    final line = text.replaceAll(_breaks, ' ');
    final direction = Directionality.of(context);
    var effective = DefaultTextStyle.of(context).style.merge(style);
    final bold = MediaQuery.boldTextOf(context);
    final letters = MediaQuery.maybeLetterSpacingOverrideOf(context);
    final words = MediaQuery.maybeWordSpacingOverrideOf(context);
    if (bold || letters != null || words != null) {
      effective = effective.copyWith(
        fontWeight: bold ? FontWeight.bold : null,
        letterSpacing: letters,
        wordSpacing: words,
      );
    }
    final width = TextPainter.computeWidth(
      text: TextSpan(text: line, style: effective),
      textDirection: direction,
      textScaler: MediaQuery.textScalerOf(context),
      locale: Localizations.maybeLocaleOf(context),
      maxLines: 1,
    );
    return LayoutBuilder(
      builder: (context, bounds) {
        final clipped = width > bounds.maxWidth;
        final animate =
            clipped && !context.disableAnimations && !Motion.fadesOnly(context);
        final child = animate
            ? AutoScrollText(
                line,
                textDirection: direction,
                style: style,
                mode: AutoScrollTextMode.bouncing,
                velocity: const Velocity(pixelsPerSecond: Offset(38, 0)),
                delayBefore: const Duration(milliseconds: 1200),
                pauseAtEnd: const Duration(milliseconds: 1200),
                pauseBetween: const Duration(seconds: 2),
              )
            : Text(
                line,
                style: style,
                maxLines: 1,
                softWrap: false,
                overflow: TextOverflow.clip,
                semanticsLabel: line == text ? null : text,
              );
        if (!clipped) return child;
        return Tooltip(
          message: text,
          excludeFromSemantics: true,
          child: Semantics(
            label: text,
            excludeSemantics: true,
            child: FadedScroll._line(
              direction,
              key: ValueKey((line, direction, animate)),
              child: child,
            ),
          ),
        );
      },
    );
  }
}
