import 'dart:math' as math;

import 'package:flutter/widgets.dart';
import 'package:prism_ui/prism_ui.dart';

import 'motion.dart';

class FadedScroll extends StatelessWidget {
  const FadedScroll({super.key, required this.child});
  final Widget child;

  @override
  Widget build(BuildContext context) => ShaderMask(
    blendMode: BlendMode.dstIn,
    shaderCallback: (bounds) {
      final edge = (10 / bounds.height).clamp(0.0, .5);
      const clear = Color(0x00000000), solid = Color(0xff000000);
      return LinearGradient(
        begin: Alignment.topCenter,
        end: Alignment.bottomCenter,
        colors: const [clear, solid, solid, clear],
        stops: [0, edge, 1 - edge, 1],
      ).createShader(bounds);
    },
    child: child,
  );
}

/// Fixed-extent results with stable, unique row identities.
class FilteredList<T extends Object> extends StatefulWidget {
  const FilteredList({
    super.key,
    required this.items,
    required this.id,
    required this.extent,
    required this.row,
    required this.scroll,
    this.footer,
    this.empty,
    this.animate = true,
  });

  final List<T> items;
  final Object Function(T) id;
  final double extent;
  final Widget Function(T) row;
  final ScrollController scroll;
  final Widget? footer, empty;
  final bool animate;

  @override
  State<FilteredList<T>> createState() => _FilteredListState<T>();
}

class _RowKey extends ValueKey<Object> {
  const _RowKey(super.value);
}

typedef _Frame<T> = ({T item, double y, double shown});

// A null index is a departing row, anchored in the viewport rather than the list.
typedef _Flight<T> = ({
  T item,
  int? index,
  double anchor,
  Animation<Offset> slide,
  Animation<double>? opacity,
});

class _FilteredListState<T extends Object> extends State<FilteredList<T>>
    with SingleTickerProviderStateMixin {
  static const _top = 10.0;
  static const _still = AlwaysStoppedAnimation(Offset.zero);
  final _flights = <Object, _Flight<T>>{};
  AnimationController? _change;
  ScrollController? _listening;
  bool _fadeOnly = false;

  AnimationController _controller() =>
      AnimationController(vsync: this)..addStatusListener((status) {
        if (status == AnimationStatus.completed) _finish();
      });

  void _clear() {
    _listening?.removeListener(_finish);
    _listening = null;
    _change?.stop();
    _flights.clear();
  }

  void _finish() {
    if (_flights.isNotEmpty) setState(_clear);
  }

  @override
  void dispose() {
    _listening?.removeListener(_finish);
    _change?.dispose();
    super.dispose();
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final fade = Motion.fadesOnly(context);
    if (fade != _fadeOnly || (!fade && context.disableAnimations)) _clear();
    _fadeOnly = fade;
  }

  @override
  void didUpdateWidget(FilteredList<T> oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.scroll != widget.scroll ||
        oldWidget.extent != widget.extent) {
      _clear();
      return;
    }
    if (!widget.animate) _clear();
    final old = oldWidget.items;
    final items = widget.items;
    if (identical(old, items)) return;

    final position = widget.scroll.positions.singleOrNull;
    if (position == null || !position.hasViewportDimension) {
      _clear();
      return;
    }
    final offset = position.pixels;
    final height = position.viewportDimension;
    // A refreshed page or a longer page with the same prefix isn't a filter.
    // A visible suffix restored by a filter still opens from the last gap.
    if (old.length <= items.length) {
      var i = 0;
      while (i < old.length && oldWidget.id(old[i]) == widget.id(items[i])) {
        i++;
      }
      if (i == old.length &&
          (i == items.length ||
              offset != 0 ||
              (oldWidget.footer != null && _flights.isEmpty) ||
              _top + i * widget.extent >= height)) {
        return;
      }
    }
    if (offset != 0) position.jumpTo(0);
    if (!widget.animate ||
        height <= _top ||
        (!_fadeOnly && context.disableAnimations)) {
      _clear();
      return;
    }

    _transition(oldWidget, offset, height);
  }

  void _transition(FilteredList<T> oldWidget, double offset, double height) {
    final old = oldWidget.items;
    final items = widget.items;
    final extent = widget.extent;
    final starts = <Object, _Frame<T>>{};
    if (_flights.isNotEmpty) {
      // Sample the actual paint animations before reusing the ticker. In
      // particular, a partly faded exit can become an entrance again.
      for (final entry in _flights.entries) {
        final flight = entry.value;
        final shown = flight.opacity?.value ?? 1.0;
        if (shown == 0 && flight.index == null) continue;
        final y = flight.anchor + flight.slide.value.dy * extent;
        final index = flight.index;
        final item = index == null ? flight.item : old[index];
        starts[entry.key] = (item: item, y: y, shown: shown);
      }
      _clear();
    } else {
      final first = math.max(0, ((offset - _top) / extent).floor());
      final last = math.min(
        old.length,
        ((offset + height - _top) / extent).ceil(),
      );
      for (var i = first; i < last; i++) {
        final y = _top + i * extent - offset;
        starts[oldWidget.id(old[i])] = (item: old[i], y: y, shown: 1);
      }
    }

    final count = math.min(items.length, ((height - _top) / extent).ceil());
    final targets = <Object, int>{};
    var missing = 0;
    for (var i = 0; i < count; i++) {
      final key = widget.id(items[i]);
      targets[key] = i;
      if (!starts.containsKey(key)) missing++;
    }
    // Keep only viewport-sized state. A survivor from outside enters at the
    // nearest edge, not through the gap used for a genuinely new result.
    for (var i = 0; missing > 0 && i < old.length; i++) {
      final key = oldWidget.id(old[i]);
      if (!targets.containsKey(key) || starts.containsKey(key)) continue;
      final y = _top + i * extent - offset;
      starts[key] = (item: old[i], y: y.clamp(-extent, height), shown: 1);
      missing--;
    }

    final change = _change ??= _controller();
    final move = _fadeOnly
        ? change
        : change.drive(
            CurveTween(
              curve: const Interval(.14, 1, curve: Curves.easeInOutCubic),
            ),
          );
    final exit = _fadeOnly
        ? change
        : change.drive(
            CurveTween(curve: const Interval(0, .4, curve: Curves.easeOut)),
          );
    var changed = false;
    void add(Object key, _Frame<T> start, double? end, {int? index}) {
      final anchor = index == null ? start.y : end!;
      final slide = _fadeOnly || end == null || start.y == end
          ? _still
          : Tween<Offset>(
              begin: Offset(0, (start.y - anchor) / extent),
              end: Offset(0, (end - anchor) / extent),
            ).animate(move);
      final shown = end == null ? 0.0 : 1.0;
      final opacity = start.shown == shown
          ? null
          : Tween<double>(
              begin: start.shown,
              end: shown,
            ).animate(end == null ? exit : move);
      if (slide != _still || opacity != null) changed = true;
      _flights[key] = (
        item: index == null ? start.item : items[index],
        index: index,
        anchor: anchor,
        slide: slide,
        opacity: opacity,
      );
    }

    var gap = _top;
    for (final entry in targets.entries) {
      final index = entry.value;
      final start = starts.remove(entry.key);
      add(
        entry.key,
        start ?? (item: items[index], y: gap - extent / 2, shown: 0.0),
        _top + index * extent,
        index: index,
      );
      if (start != null) gap = start.y + extent;
    }
    for (var i = count; starts.isNotEmpty && i < items.length; i++) {
      final key = widget.id(items[i]);
      final start = starts.remove(key);
      if (start != null && !_fadeOnly) add(key, start, height);
    }
    for (final entry in starts.entries) {
      if (entry.value.shown > 0) add(entry.key, entry.value, null);
    }
    if (!changed) {
      _clear();
      return;
    }
    // A keyboard jump or a drag takes precedence over the viewport snapshot.
    _listening = widget.scroll..addListener(_finish);
    change.duration = Duration(milliseconds: _fadeOnly ? 110 : 260);
    change.forward(from: 0);
  }

  Widget _row(Object key, T item, _Flight<T>? flight) {
    Widget child = widget.row(item);
    if (flight?.opacity case final opacity?) {
      child = FadeTransition(
        opacity: opacity,
        child: _fadeOnly
            ? child
            : ClipRect(clipper: _Reveal(opacity), child: child),
      );
    }
    return SlideTransition(
      key: _RowKey(key),
      position: flight?.slide ?? _still,
      child: child,
    );
  }

  @override
  Widget build(BuildContext context) {
    final items = widget.items;
    final moving = _flights.isNotEmpty;
    return FadedScroll(
      child: Stack(
        fit: StackFit.expand,
        children: [
          ListView.builder(
            controller: widget.scroll,
            padding: const EdgeInsets.symmetric(vertical: _top),
            itemExtent: widget.extent,
            scrollCacheExtent: moving
                ? const ScrollCacheExtent.pixels(0)
                : null,
            itemCount: items.length + (widget.footer == null ? 0 : 1),
            findChildIndexCallback: moving
                ? (key) => _flights[(key as _RowKey).value]?.index
                : null,
            itemBuilder: (_, index) {
              if (index == items.length) return Center(child: widget.footer);
              final item = items[index];
              final key = widget.id(item);
              return _row(key, item, _flights[key]);
            },
          ),
          for (final entry in _flights.entries)
            if (entry.value.index == null)
              Positioned(
                key: _RowKey(entry.key),
                top: entry.value.anchor,
                left: 0,
                right: 0,
                height: widget.extent,
                child: IgnorePointer(
                  child: ExcludeFocus(
                    child: ExcludeSemantics(
                      child: _row(entry.key, entry.value.item, entry.value),
                    ),
                  ),
                ),
              ),
          if (!moving && items.isEmpty) ?widget.empty,
        ],
      ),
    );
  }
}

class _Reveal extends CustomClipper<Rect> {
  _Reveal(this.amount) : super(reclip: amount);
  final Animation<double> amount;

  @override
  Rect getClip(Size size) => Rect.fromCenter(
    center: size.center(Offset.zero),
    width: size.width,
    height: size.height * amount.value,
  );

  @override
  bool shouldReclip(_Reveal oldClipper) => amount != oldClipper.amount;
}
