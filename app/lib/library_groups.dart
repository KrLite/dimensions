part of 'main.dart';

class _InstanceGroups extends StatefulWidget {
  const _InstanceGroups({
    required this.rows,
    required this.names,
    required this.onGroupMenu,
    required this.onInstanceMenu,
    required this.layouts,
    required this.controller,
    required this.grid,
    required this.archived,
    required this.locked,
    required this.currentId,
    required this.selection,
    required this.onChoose,
    required this.onRestore,
    required this.onMove,
  });

  final List<Instance> rows;
  final Set<String> names;
  final void Function(String, Offset) onGroupMenu;
  final void Function(Instance, Offset) onInstanceMenu;
  final Map<String, InstanceLayout> layouts;
  final ScrollController controller;
  final bool grid, archived, locked;
  final String? currentId;
  final Set<String>? selection;
  final ValueChanged<Instance> onChoose;
  final ValueChanged<Instance> onRestore;
  final void Function(Instance, String) onMove;

  @override
  State<_InstanceGroups> createState() => _InstanceGroupsState();
}

class _SectionBounds {
  double top = 0, bottom = 0;
}

class _InstanceGroup extends _SectionBounds {
  _InstanceGroup(this.name);
  bool entering = false, leaving = false;
  final String name;
  final rows = <Instance>[];
  int lane = 0;
}

class _InstanceGroupsState extends State<_InstanceGroups>
    with TickerProviderStateMixin {
  late final _change = AnimationController(vsync: this, value: 1);
  final _moved = <String>{};
  final folded = <String>{};
  final _target = ValueNotifier<String?>(null);
  final _pointer = ValueNotifier(Offset.zero);
  late List<_InstanceGroup> _groups;
  Instance? _drag;
  bool _paired = false;
  EdgeDraggingAutoScroller? _scroller;

  bool get canDrag => !widget.locked && !widget.archived;
  String groupOf(Instance row) => widget.layouts[row.id]?.group ?? '';
  String iconOf(Instance row) => widget.layouts[row.id]?.icon ?? 'grass';

  @override
  void initState() {
    super.initState();
    _groupRows();
  }

  void _finishChange() {
    _groups.removeWhere((group) => group.leaving);
    _moved.clear();
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final duration = _libraryDuration(context);
    if (_change.isAnimating && _change.duration != duration) {
      _change.value = 1;
      _finishChange();
    }
  }

  void _groupRows([_InstanceGroups? old]) {
    final groups = {
      for (final name in widget.names) name: _InstanceGroup(name),
    };
    for (final row in widget.rows) {
      final name = groupOf(row);
      (groups[name] ??= _InstanceGroup(name)).rows.add(row);
    }
    if (old != null && widget.layouts != old.layouts && !widget.archived) {
      final previous = {
        for (final group in _groups)
          if (!group.leaving) group.name: group,
      };
      _moved.clear();
      for (final row in widget.rows) {
        final before = old.layouts[row.id];
        if (before != null && before.group != groupOf(row)) _moved.add(row.id);
      }
      if (_moved.isNotEmpty || !setEquals(old.names, widget.names)) {
        final duration = _libraryDuration(context);
        if (duration != Duration.zero) {
          for (final group in groups.values) {
            group.entering = !previous.containsKey(group.name);
          }
          for (final group in previous.values) {
            if (!groups.containsKey(group.name)) {
              group.leaving = true;
              groups[group.name] = group;
            }
          }
          _change.duration = duration;
          _change.forward(from: 0).whenComplete(() {
            if (mounted) setState(_finishChange);
          });
        } else {
          _moved.clear();
        }
      }
      folded.removeWhere(
        (name) => name.isNotEmpty && !widget.names.contains(name),
      );
    }
    // The empty key sorts first, but is never a persistent named group.
    _groups = groups.values.toList()..sort((a, b) => a.name.compareTo(b.name));
  }

  @override
  void didUpdateWidget(_InstanceGroups oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.layouts != widget.layouts ||
        !setEquals(oldWidget.names, widget.names) ||
        !listEquals(oldWidget.rows, widget.rows)) {
      _groupRows(oldWidget);
    }
    if (_drag case final row?
        when !canDrag ||
            oldWidget.controller != widget.controller ||
            !widget.rows.contains(row) ||
            (oldWidget.layouts[row.id]?.group ?? '') != groupOf(row)) {
      _stopDrag();
    }
  }

  @override
  void dispose() {
    _scroller?.stopAutoScroll();
    _change.dispose();
    _target.dispose();
    _pointer.dispose();
    super.dispose();
  }

  void _stopDrag() {
    _scroller?.stopAutoScroll();
    _scroller = null;
    _drag = null;
    _target.value = null;
  }

  void startDrag(BuildContext source, Instance row, Offset position) {
    if (!canDrag || _drag != null) return;
    _scroller = EdgeDraggingAutoScroller(
      Scrollable.of(source),
      velocityScalar: 36,
      onScrollViewScrolled: _followPointer,
    );
    setState(() => _drag = row);
    moveDrag(row, position);
    // The temporary ungroup target can extend a previously short list.
    if (_emptyTarget != null) {
      WidgetsBinding.instance.addPostFrameCallback((_) => _followPointer());
    }
  }

  void moveDrag(Instance row, Offset position) {
    if (_drag != row) return;
    final box = context.findRenderObject()! as RenderBox;
    _pointer.value = box.globalToLocal(position);
    _followPointer();
  }

  // The auto-scroller stores the target relative to the scroll origin. Refresh
  // it after each step so holding still at the edge continues scrolling.
  void _followPointer() {
    if (!mounted || _drag == null || !widget.controller.hasClients) return;
    final box = context.findRenderObject()! as RenderBox;
    final local = _pointer.value;
    if (local.dx < 0 || local.dx >= box.size.width) {
      _scroller!.stopAutoScroll();
      _target.value = null;
      return;
    }
    final edge = math.min(36.0, box.size.height / 2);
    _scroller!.startAutoScrollIfNecessary(
      Rect.fromCenter(
        center: box.localToGlobal(local),
        width: 1,
        height: 2 * edge,
      ),
    );
    _updateTarget();
  }

  void _updateTarget() {
    final row = _drag;
    if (!mounted || row == null || !widget.controller.hasClients) return;
    final box = context.findRenderObject()! as RenderBox;
    final point = _pointer.value;
    String? name;
    if (box.size.contains(point)) {
      final y = point.dy + widget.controller.offset;
      final lane = _paired && point.dx >= box.size.width / 2 ? 1 : 0;
      for (final group in _groups) {
        if (group.lane != lane || group.leaving) continue;
        if (y < group.top) break;
        if (y < group.bottom) {
          name = group.name;
          break;
        }
      }
      if (_emptyTarget case final group?
          when y >= group.top && y < group.bottom) {
        name = '';
      }
    }
    _target.value = name == groupOf(row) ? null : name;
  }

  void endDrag(Instance row, {bool cancel = false}) {
    if (_drag != row) return;
    _updateTarget();
    final name = _target.value;
    setState(_stopDrag);
    if (!cancel && canDrag && name != null) widget.onMove(row, name);
  }

  final _ungroup = _InstanceGroup('');
  _InstanceGroup? get _emptyTarget =>
      _drag != null && _groups.firstOrNull?.name != '' ? _ungroup : null;

  @override
  Widget build(BuildContext context) {
    final colors = context.colorScheme;
    return Stack(
      fit: StackFit.expand,
      clipBehavior: Clip.none,
      children: [
        _GroupViewport(
          grid: widget.grid,
          controller: widget.controller,
          storageKey: PageStorageKey(('instances', widget.archived)),
          count: _groups.length,
          onLayout: (layout, paired) => _paired = paired,
          leading: _emptyTarget == null
              ? null
              : (layout, header) => section(_ungroup, layout, header),
          section: (index, lane, layout, header) {
            final group = _groups[index]..lane = lane;
            return section(group, layout, header);
          },
        ),
        if (_drag case final row?)
          ValueListenableBuilder(
            valueListenable: _pointer,
            child: IgnorePointer(
              child: ExcludeSemantics(
                child: DecoratedBox(
                  decoration: ShapeDecoration(
                    color: SurfaceLevel.floatingOf(colors).colorOf(colors),
                    shape: AppShape.md,
                    shadows: [
                      BoxShadow(
                        color: colors.shadow.withValues(alpha: .18),
                        blurRadius: 14,
                        offset: const Offset(0, 4),
                      ),
                    ],
                  ),
                  child: Padding(
                    padding: const EdgeInsets.all(8),
                    child: InstanceIcon(
                      iconOf(row),
                      size: 44,
                      preview: _preview,
                    ),
                  ),
                ),
              ),
            ),
            builder: (_, point, child) => Positioned(
              left: point.dx - 30,
              top: point.dy < 70 ? point.dy + 10 : point.dy - 70,
              child: child!,
            ),
          ),
      ],
    );
  }

  Widget section(_InstanceGroup group, _GroupGrid layout, double header) {
    final name = group.name;
    return _LibrarySection(
      key: ValueKey((name, group.rows.isEmpty)),
      bounds: group,
      title: name.isEmpty ? t.library.ungrouped : name,
      count: group.rows.length,
      header: header,
      layout: layout,
      scroll: widget.controller,
      folded: () => folded.contains(name),
      toggle: () {
        if (!folded.remove(name)) folded.add(name);
      },
      leaving: group.leaving,
      visibility: group.leaving
          ? ReverseAnimation(_change)
          : group.entering
          ? _change
          : null,
      keepMounted: _drag != null && groupOf(_drag!) == name,
      target: _target,
      targetName: name,
      onMenu:
          name.isEmpty ||
              widget.archived ||
              widget.selection != null ||
              widget.locked
          ? null
          : (point) => widget.onGroupMenu(name, point),
      id: (i) => group.rows[i].id,
      tile: (i) {
        final row = group.rows[i];
        final tile = _InstanceTile(owner: this, row: row);
        return _moved.contains(row.id) && !group.entering
            ? FadeTransition(opacity: _change, child: tile)
            : tile;
      },
    );
  }
}

class _GroupViewport extends StatefulWidget {
  const _GroupViewport({
    required this.grid,
    required this.controller,
    required this.count,
    required this.section,
    required this.onLayout,
    this.leading,
    this.storageKey,
    this.filter,
  });
  final String? filter;
  final bool grid;
  final ScrollController controller;
  final Key? storageKey;
  final int count;
  final Widget Function(int, int, _GroupGrid, double) section;
  final Widget Function(_GroupGrid, double)? leading;
  final void Function(_GroupGrid, bool) onLayout;

  @override
  State<_GroupViewport> createState() => _GroupViewportState();
}

class _GroupViewportState extends State<_GroupViewport>
    with SingleTickerProviderStateMixin {
  late final _switch = AnimationController(vsync: this, value: 1);
  Duration get _duration =>
      _libraryDuration(context, const Duration(milliseconds: 180));

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_switch.isAnimating && _switch.duration != _duration) _switch.value = 1;
  }

  @override
  void didUpdateWidget(_GroupViewport oldWidget) {
    super.didUpdateWidget(oldWidget);
    if ((widget.grid != oldWidget.grid || widget.filter != oldWidget.filter) &&
        _duration != Duration.zero) {
      _switch.duration = _duration;
      _switch.forward(from: .2);
    }
  }

  @override
  void dispose() {
    _switch.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final space = context.dependOnInheritedWidgetOfExactType<_GridSpace>()!;
    final grid = widget.grid;
    final scaler = MediaQuery.textScalerOf(context);
    double line(AppTextStyle style) =>
        (scaler.scale(style.size) * style.leading / style.size).ceilToDouble();
    final extent = grid
        ? 100 + 2 * line(AppTextStyle.footnote) + line(AppTextStyle.caption1)
        : math.max(
            66.0,
            24 + line(AppTextStyle.subheadline) + line(AppTextStyle.footnote),
          );
    final header = math.max(50.0, 24 + line(AppTextStyle.callout));
    return LayoutBuilder(
      builder: (context, bounds) {
        final paired = !grid && bounds.maxWidth >= 640 && widget.count > 1;
        final layout = _GroupGrid(
          space: space,
          width: paired ? (bounds.maxWidth - 12) / 2 : bounds.maxWidth,
          stride: extent + 8,
          grid: grid,
          rtl: Directionality.of(context) == TextDirection.rtl,
          visibility: _switch,
        );
        widget.onLayout(layout, paired);
        return CustomScrollView(
          key: widget.storageKey,
          controller: widget.controller,
          slivers: [
            if (widget.leading case final leading?) leading(layout, header),
            if (paired)
              SliverCrossAxisGroup(
                slivers: [
                  for (final lane in [0, 1])
                    SliverPadding(
                      padding: EdgeInsets.only(
                        left: lane == 1 ? 6 : 0,
                        right: lane == 0 ? 6 : 0,
                      ),
                      sliver: SliverMainAxisGroup(
                        slivers: [
                          for (var i = lane; i < widget.count; i += 2)
                            widget.section(i, lane, layout, header),
                        ],
                      ),
                    ),
                ],
              )
            else
              for (var i = 0; i < widget.count; i++)
                widget.section(i, 0, layout, header),
            const SliverToBoxAdapter(child: SizedBox(height: 90)),
          ],
        );
      },
    );
  }
}

// The section bounds, hit testing and virtualized tiles all use the same
// interpolated row geometry, including during a reversal of the side panel.
class _GroupGrid extends SliverGridDelegate implements SliverGridLayout {
  _GroupGrid({
    required _GridSpace space,
    required double width,
    required this.stride,
    required this.visibility,
    required this.grid,
    required this.rtl,
  }) {
    if (!grid) {
      wide = narrow = 1;
      start = end = pitch = width - 8;
      t = shift = 0;
      return;
    }
    final shrinking = space.from >= space.to;
    final larger = shrinking ? space.from : space.to;
    final smaller = shrinking ? space.to : space.from;
    wide = _columns(larger);
    narrow = _columns(smaller);
    t = shrinking ? space.progress : 1 - space.progress;
    start = (larger - 8) / wide;
    end = (smaller - 8) / narrow;
    pitch = _mix(start, end);
    shift = const Interval(.25, .75, curve: Curves.easeInOut).transform(t);
  }

  final double stride;
  final Animation<double> visibility;
  final bool grid, rtl;
  late final int wide, narrow;
  late final double t, start, end, pitch, shift;

  double _mix(double a, double b) => a + (b - a) * t;
  double _top(int i) => _mix((i ~/ wide) * stride, (i ~/ narrow) * stride);

  @override
  SliverGridLayout getLayout(SliverConstraints constraints) => this;

  @override
  bool shouldRelayout(_GroupGrid old) =>
      stride != old.stride ||
      rtl != old.rtl ||
      wide != old.wide ||
      narrow != old.narrow ||
      t != old.t ||
      start != old.start ||
      end != old.end;

  // Do not sweep a wrapping tile diagonally across the labels in its row.
  // Change its column between the outgoing and incoming fades.
  double opacity(int index) {
    if (t == 0 || t == 1 || index ~/ wide == index ~/ narrow) return 1;
    return 1 - math.min(1.0, math.min(t, 1 - t) * 4);
  }

  @override
  SliverGridGeometry getGeometryForChildIndex(int index) {
    final from = index % wide;
    final to = index % narrow;
    final x = (from + (to - from) * shift) * pitch;
    return SliverGridGeometry(
      scrollOffset: _top(index),
      crossAxisOffset: rtl ? _mix(wide * start, narrow * end) - pitch - x : x,
      mainAxisExtent: stride,
      crossAxisExtent: pitch - 8,
    );
  }

  @override
  double computeMaxScrollOffset(int childCount) =>
      childCount == 0 ? 0 : _top(childCount - 1) + stride;

  // Row starts remain monotonic even while several cells are wrapping.
  int _lowerBound(double y, {bool strict = false}) {
    if (y < 0) return 0;
    int perRow(int n) =>
        (strict ? (y / stride).floor() + 1 : (y / stride).ceil()) * n;
    if (t == 0 || wide == narrow) return perRow(wide);
    if (t == 1) return perRow(narrow);
    var low = perRow(narrow), high = perRow(wide);
    while (low < high) {
      final mid = (low + high) ~/ 2;
      final top = _top(mid);
      if (strict ? top <= y : top < y) {
        low = mid + 1;
      } else {
        high = mid;
      }
    }
    return low;
  }

  @override
  int getMinChildIndexForScrollOffset(double scrollOffset) =>
      _lowerBound(scrollOffset - stride, strict: true);

  @override
  int getMaxChildIndexForScrollOffset(double scrollOffset) =>
      math.max(0, _lowerBound(scrollOffset) - 1);
}

// A local scroll offset keeps the lazy grid alive across both ends of a fold.
// Only its revealed extent contributes to the surrounding viewport.
class _SectionRows extends SingleChildRenderObjectWidget {
  const _SectionRows({
    required this.extent,
    required this.hidden,
    required Widget sliver,
  }) : super(child: sliver);
  final double extent, hidden;

  @override
  RenderObject createRenderObject(BuildContext context) =>
      _RenderSectionRows(extent, hidden);

  @override
  void updateRenderObject(
    BuildContext context,
    _RenderSectionRows renderObject,
  ) {
    renderObject.update(extent, hidden);
  }
}

class _RenderSectionRows extends RenderProxySliver {
  _RenderSectionRows(this._extent, this._hidden);
  double _extent, _hidden;

  void update(double extent, double hidden) {
    if (_extent == extent && _hidden == hidden) return;
    _extent = extent;
    _hidden = hidden;
    markNeedsLayout();
  }

  @override
  void performLayout() {
    child!.layout(
      _hidden == 0
          ? constraints
          : constraints.copyWith(
              scrollOffset: constraints.scrollOffset + _hidden,
            ),
      parentUsesSize: true,
    );
    geometry = SliverGeometry(
      scrollExtent: _extent,
      paintExtent: calculatePaintOffset(constraints, from: 0, to: _extent),
      maxPaintExtent: _extent,
      cacheExtent: calculateCacheOffset(constraints, from: 0, to: _extent),
      hasVisualOverflow: true,
    );
  }
}

// Keep the whole heading inside the rounded shape while the next section
// pushes it out. The viewport, not a shrinking radius, clips the departing edge.
class _SectionClip extends CustomClipper<RRect> {
  const _SectionClip(this.top);
  final double top;

  @override
  RRect getClip(Size size) =>
      AppRadius.xl.toRRect(Rect.fromLTRB(0, top, size.width, size.height));

  @override
  bool shouldReclip(_SectionClip oldClipper) => top != oldClipper.top;
}

class _LibrarySection extends StatefulWidget {
  const _LibrarySection({
    required super.key,
    required this.bounds,
    required this.title,
    required this.count,
    required this.header,
    required this.layout,
    required this.scroll,
    required this.folded,
    required this.toggle,
    required this.id,
    required this.tile,
    this.leaving = false,
    this.keepMounted = false,
    this.visibility,
    this.target,
    this.targetName,
    this.onMenu,
  });
  final _SectionBounds bounds;
  final String title;
  final int count;
  final double header;
  final _GroupGrid layout;
  final ScrollController scroll;
  final bool Function() folded;
  final VoidCallback toggle;
  final String Function(int) id;
  final Widget Function(int) tile;
  final bool leaving, keepMounted;
  final Animation<double>? visibility;
  final ValueListenable<String?>? target;
  final String? targetName;
  final ValueChanged<Offset>? onMenu;

  @override
  State<_LibrarySection> createState() => _LibrarySectionState();
}

class _LibrarySectionState extends State<_LibrarySection>
    with SingleTickerProviderStateMixin {
  bool get open => !widget.leaving && widget.count > 0 && !widget.folded();
  late final _unfold = AnimationController(vsync: this, value: open ? 1 : 0);
  double _skipped = 0;
  double _reversal = 1;
  bool get _animate => !Motion.fadesOnly(context) && !context.disableAnimations;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (!_animate && _unfold.isAnimating) _unfold.value = open ? 1 : 0;
  }

  @override
  void didUpdateWidget(_LibrarySection oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.leaving != oldWidget.leaving) {
      UnfoldMotion.run(_unfold, open: open, animate: _animate);
    }
  }

  @override
  void dispose() {
    _unfold.dispose();
    super.dispose();
  }

  void _toggle() {
    final scroll = widget.scroll;
    final top = widget.bounds.top;
    // Fold from the visible row. If reversed, unwind that offset continuously.
    if (!_unfold.isAnimating) {
      _skipped = open ? math.max(0, scroll.offset - top) : 0;
      _reversal = 1;
      if (_skipped > 0) scroll.jumpTo(top);
    } else if (!open && _skipped > 0) {
      _reversal = math.min(_reversal, _unfold.value);
    }
    setState(widget.toggle);
    UnfoldMotion.run(_unfold, open: open, animate: _animate);
  }

  Widget _header() {
    final colors = context.colorScheme;
    final empty = widget.count == 0;
    final duration = _libraryDuration(context);
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onSecondaryTapUp: widget.onMenu == null
          ? null
          : (event) => widget.onMenu!(event.globalPosition),
      child: SizedBox(
        height: widget.header,
        child: Semantics(
          header: true,
          expanded: empty ? null : open,
          child: Padding(
            padding: const EdgeInsets.all(4),
            child: ChoiceSurface(
              shape: AppShape.all(AppCorner.xl - 4),
              fill: Colors.transparent,
              inert: empty,
              onPressed: empty ? null : _toggle,
              padding: const EdgeInsets.symmetric(horizontal: 12),
              child: Row(
                spacing: 8,
                children: [
                  Expanded(
                    child: Text(
                      widget.title,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: AppTextStyle.callout
                          .of(context, emphasized: true)
                          .copyWith(color: colors.onSurface),
                    ),
                  ),
                  AnimatedSwitcher(
                    key: ValueKey(duration),
                    duration: duration,
                    child: Text(
                      '${widget.count}',
                      key: ValueKey(widget.count),
                      style: AppTextStyle.footnote
                          .of(context)
                          .toTabular
                          .copyWith(color: colors.onSurfaceVariant),
                    ),
                  ),
                  if (!empty)
                    RotationTransition(
                      turns: _unfold.drive(UnfoldMotion.chevronTurns),
                      child: GlyphIcon(
                        Glyphs.chevronDown,
                        size: 18,
                        color: colors.onSurfaceVariant,
                      ),
                    ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _surface(Widget header, Color card, double floating, double lift) {
    final colors = context.colorScheme;
    final raised = Color.lerp(
      card,
      SurfaceLevel.floatingOf(colors).colorOf(colors),
      floating,
    )!;
    final shadow = colors.brightness == Brightness.dark ? lift * 3 : lift;
    final shape = AppShape.vertical(
      top: AppCorner.xl,
      bottom: AppCorner.xl * floating,
    );
    Widget surface(Color fill) => DecoratedBox(
      decoration: ShapeDecoration(
        color: fill,
        shape: shape,
        shadows: lift == 0
            ? null
            : [
                BoxShadow(
                  color: colors.shadow.withValues(alpha: .08 * shadow),
                  blurRadius: 16,
                  offset: const Offset(0, 4),
                ),
                BoxShadow(
                  color: colors.shadow.withValues(alpha: .04 * shadow),
                  blurRadius: 3,
                  offset: const Offset(0, 1),
                ),
              ],
      ),
      child: header,
    );
    final target = widget.target;
    if (target == null) return surface(raised);
    return ValueListenableBuilder(
      valueListenable: target,
      builder: (_, name, _) {
        final active = name == widget.targetName;
        if (!_animate) {
          return surface(active ? colors.primaryContainer : raised);
        }
        return TweenAnimationBuilder<double>(
          tween: Tween(end: active ? 1.0 : 0.0),
          duration: context.motionDuration(const Duration(milliseconds: 130)),
          builder: (_, amount, _) =>
              surface(Color.lerp(raised, colors.primaryContainer, amount)!),
        );
      },
    );
  }

  @override
  Widget build(BuildContext context) {
    final card = SurfaceLevel.card.colorOf(context.colorScheme);
    final header = IgnorePointer(ignoring: widget.leaving, child: _header());
    final layout = widget.layout;
    final height = layout.computeMaxScrollOffset(widget.count);
    return AnimatedBuilder(
      animation: _unfold,
      child: SliverFadeTransition(
        opacity: layout.visibility,
        sliver: SliverPadding(
          padding: const EdgeInsets.symmetric(horizontal: 8),
          sliver: SliverGrid.builder(
            gridDelegate: layout,
            itemCount: widget.count,
            itemBuilder: (_, index) {
              final opacity = layout.opacity(index);
              return Padding(
                key: ValueKey(widget.id(index)),
                padding: const EdgeInsets.only(bottom: 8),
                child: IgnorePointer(
                  ignoring: opacity < .5,
                  child: Opacity(opacity: opacity, child: widget.tile(index)),
                ),
              );
            },
          ),
        ),
      ),
      builder: (_, grid) {
        final t = _unfold.value;
        final skipped = _unfold.isCompleted
            ? 0.0
            : _skipped.clamp(0.0, height) *
                  (_reversal == 1
                      ? 1
                      : math.min(1.0, (1 - t) / (1 - _reversal)));
        final remaining = height - skipped;
        final shown = remaining * t;
        final total = widget.header + shown;
        Widget? heading;
        (double, double)? previous;
        return SliverLayoutBuilder(
          builder: (_, constraints) {
            final bounds = widget.bounds;
            bounds.top = constraints.precedingScrollExtent;
            bounds.bottom = bounds.top + total;
            if (!widget.keepMounted &&
                (constraints.remainingCacheExtent <= 0 ||
                    constraints.scrollOffset + constraints.cacheOrigin >=
                        total)) {
              return SliverPadding(
                padding: EdgeInsets.only(bottom: total + 12),
              );
            }
            // A sparse final grid row must not appear before the first row.
            // Lists slide as a block, limited to the visible viewport.
            final travel = layout.grid
                ? math.min(remaining, AppCorner.xl)
                : math.max(
                    0.0,
                    math.min(remaining, constraints.viewportMainAxisExtent) -
                        layout.stride * .5,
                  );
            final offset = constraints.scrollOffset;
            final floating = math.max(1 - t, (offset / 16).clamp(0.0, 1.0));
            final lift = (math.min(offset, shown - offset) / 16).clamp(
              0.0,
              1.0,
            );
            if (previous != (floating, lift)) {
              previous = (floating, lift);
              heading = PinnedHeaderSliver(
                child: _surface(header, card, floating, lift),
              );
            }
            final section = SliverPadding(
              padding: const EdgeInsets.only(bottom: 12),
              sliver: SectionEdge(
                header: widget.header,
                sliver: SliverClipRRect(
                  clipper: _SectionClip(
                    math.min(shown, constraints.scrollOffset),
                  ),
                  clipOverlap: ClipOverlapBehavior.none,
                  sliver: DecoratedSliver(
                    decoration: BoxDecoration(color: card),
                    sliver: SliverMainAxisGroup(
                      slivers: [
                        heading!,
                        if (!_unfold.isDismissed)
                          _SectionRows(
                            extent: shown,
                            hidden: skipped + travel * (1 - t),
                            sliver: SliverIgnorePointer(
                              ignoring: _unfold.isAnimating,
                              sliver: grid,
                            ),
                          ),
                      ],
                    ),
                  ),
                ),
              ),
            );
            final visibility = widget.visibility;
            return visibility == null
                ? section
                : SliverFadeTransition(opacity: visibility, sliver: section);
          },
        );
      },
    );
  }
}

class _InstanceTile extends StatefulWidget {
  const _InstanceTile({required this.owner, required this.row});
  final _InstanceGroupsState owner;
  final Instance row;

  @override
  State<_InstanceTile> createState() => _InstanceTileState();
}

class _InstanceTileState extends State<_InstanceTile>
    with AutomaticKeepAliveClientMixin {
  _InstanceGroupsState get owner => widget.owner;
  Instance get row => widget.row;
  @override
  bool get wantKeepAlive => owner._drag == row;

  @override
  void didUpdateWidget(_InstanceTile oldWidget) {
    super.didUpdateWidget(oldWidget);
    updateKeepAlive();
  }

  // SliverGrid requests fresh children as cells wrap. Keep the contents of
  // each mounted tile stable while only its bounds and opacity are changing.
  _TileContent? _content;

  @override
  Widget build(BuildContext context) {
    super.build(context);
    final content = _content;
    if (content != null &&
        identical(content.view, owner.widget) &&
        identical(content.row, row) &&
        content.dragging == wantKeepAlive) {
      return content;
    }
    return _content = _TileContent(owner, owner.widget, row, wantKeepAlive);
  }
}

class _TileContent extends StatelessWidget {
  const _TileContent(this.owner, this.view, this.row, this.dragging);
  final _InstanceGroupsState owner;
  final _InstanceGroups view;
  final Instance row;
  final bool dragging;

  void _choose() => view.onChoose(row);

  @override
  Widget build(BuildContext context) {
    final grid = view.grid;
    final colors = context.colorScheme;
    final selected =
        view.selection?.contains(row.id) ??
        (!view.archived && view.currentId == row.id);
    final inert = view.archived && view.selection == null;
    final icon = InstanceIcon(
      owner.iconOf(row),
      size: grid ? 72 : 42,
      preview: _preview,
    );
    final labels = Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: grid
          ? CrossAxisAlignment.center
          : CrossAxisAlignment.start,
      spacing: 2,
      children: [
        Text(
          row.name,
          maxLines: grid ? 2 : 1,
          textAlign: grid ? TextAlign.center : TextAlign.start,
          overflow: TextOverflow.ellipsis,
          style: (grid ? AppTextStyle.footnote : AppTextStyle.subheadline)
              .of(context, emphasized: true)
              .copyWith(color: colors.onSurface),
        ),
        Text(
          _description(row),
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
          style: (grid ? AppTextStyle.caption1 : AppTextStyle.footnote)
              .of(context)
              .copyWith(color: colors.onSurfaceVariant),
        ),
      ],
    );
    final Widget? action = view.selection != null
        ? ExcludeFocus(
            child: Checkbox(
              isCircle: true,
              value: selected,
              onChanged: (_) => _choose(),
            ),
          )
        : view.archived
        ? IconButton(
            tooltip: t.common.restore,
            onPressed: view.locked ? null : () => view.onRestore(row),
            icon: const FaIcon(FontAwesomeIcons.arrowRotateLeft, size: 16),
          )
        : row.pinned
        ? Tooltip(
            message: t.library.pinned,
            child: GlyphIcon(
              Glyphs.pin,
              size: 18,
              color: colors.onSurfaceVariant,
              fill: 1,
            ),
          )
        : null;
    final tile = GestureDetector(
      behavior: HitTestBehavior.opaque,
      onSecondaryTapUp: view.selection != null
          ? null
          : (event) => view.onInstanceMenu(row, event.globalPosition),
      child: ChoiceSurface(
        shape: AppShape.md,
        fill: selected
            ? colors.primaryContainer
            : grid
            ? const Color(0x00000000)
            : SurfaceLevel.block.colorOf(colors),
        selected: selected,
        inert: inert,
        onPressed: inert ? null : _choose,
        child: grid
            ? Stack(
                fit: StackFit.expand,
                children: [
                  Padding(
                    padding: const EdgeInsets.fromLTRB(6, 10, 6, 4),
                    child: Column(spacing: 8, children: [icon, labels]),
                  ),
                  if (action != null)
                    PositionedDirectional(
                      top: 0,
                      end: 0,
                      child: SizedBox.square(
                        dimension: 36,
                        child: Center(child: action),
                      ),
                    ),
                ],
              )
            : Padding(
                padding: const EdgeInsets.symmetric(horizontal: 12),
                child: Row(
                  spacing: 12,
                  children: [
                    icon,
                    Expanded(child: labels),
                    ?action,
                  ],
                ),
              ),
      ),
    );
    if (!owner.canDrag) return tile;
    return GestureDetector(
      supportedDevices: const {.mouse},
      excludeFromSemantics: true,
      onPanStart: (event) =>
          owner.startDrag(context, row, event.globalPosition),
      onPanUpdate: (event) => owner.moveDrag(row, event.globalPosition),
      onPanEnd: (_) => owner.endDrag(row),
      onPanCancel: () => owner.endDrag(row, cancel: true),
      child: GestureDetector(
        supportedDevices: const {.touch, .stylus, .invertedStylus},
        excludeFromSemantics: true,
        onLongPressStart: (event) =>
            owner.startDrag(context, row, event.globalPosition),
        onLongPressMoveUpdate: (event) =>
            owner.moveDrag(row, event.globalPosition),
        onLongPressEnd: (_) => owner.endDrag(row),
        onLongPressCancel: () => owner.endDrag(row, cancel: true),
        child: Listener(
          onPointerCancel: (_) => owner.endDrag(row, cancel: true),
          child: Opacity(opacity: dragging ? .45 : 1, child: tile),
        ),
      ),
    );
  }
}
