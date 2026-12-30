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

class _InstanceGroup {
  _InstanceGroup(this.name);
  bool entering = false, leaving = false;
  final String name;
  final rows = <Instance>[];
  double top = 0, bottom = 0;
  int lane = 0;
}

class _InstanceGroupsState extends State<_InstanceGroups>
    with TickerProviderStateMixin {
  late final _change = AnimationController(vsync: this, value: 1);
  final _moved = <String>{};
  final folded = <String>{};
  late final _switch = AnimationController(vsync: this, value: 1);
  Duration get _switchDuration =>
      _libraryDuration(context, const Duration(milliseconds: 180));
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
    if (_switch.isAnimating && _switch.duration != _switchDuration) {
      _switch.value = 1;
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
    if (widget.grid != oldWidget.grid) {
      final duration = _switchDuration;
      if (duration == Duration.zero) {
        _switch.value = 1;
      } else {
        _switch.duration = duration;
        _switch.forward(from: .2);
      }
    }
  }

  @override
  void dispose() {
    _scroller?.stopAutoScroll();
    _change.dispose();
    _switch.dispose();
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
    final space = context.dependOnInheritedWidgetOfExactType<_GridSpace>()!;
    return LayoutBuilder(
      builder: (context, bounds) {
        final grid = widget.grid;
        final scaler = MediaQuery.textScalerOf(context);
        final title = grid ? AppTextStyle.footnote : AppTextStyle.subheadline;
        final subtitle = grid ? AppTextStyle.caption1 : AppTextStyle.footnote;
        double line(AppTextStyle style) =>
            (scaler.scale(style.size) * style.leading / style.size)
                .ceilToDouble();
        final extent = grid
            ? 100 + 2 * line(title) + line(subtitle)
            : math.max(66.0, 24 + line(title) + line(subtitle));
        final header = math.max(50.0, 24 + line(AppTextStyle.callout));
        _paired = !grid && bounds.maxWidth >= 640 && _groups.length > 1;
        for (final (index, group) in _groups.indexed) {
          group.lane = _paired ? index % 2 : 0;
        }
        final layout = _GroupGrid(
          space: space,
          width: _paired ? (bounds.maxWidth - 12) / 2 : bounds.maxWidth,
          stride: extent + 8,
          grid: grid,
          rtl: Directionality.of(context) == TextDirection.rtl,
        );
        Widget section(_InstanceGroup group) => _InstanceSection(
          key: ValueKey((group.name, group.rows.isEmpty)),
          owner: this,
          group: group,
          layout: layout,
          header: header,
        );
        return Stack(
          fit: StackFit.expand,
          clipBehavior: Clip.none,
          children: [
            FadedScroll(
              fadeTop: false,
              child: CustomScrollView(
                key: PageStorageKey(('instances', widget.archived)),
                controller: widget.controller,
                slivers: [
                  if (_emptyTarget case final target?) section(target),
                  if (_paired)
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
                                for (final group in _groups)
                                  if (group.lane == lane) section(group),
                              ],
                            ),
                          ),
                      ],
                    )
                  else
                    for (final group in _groups) section(group),
                  const SliverToBoxAdapter(child: SizedBox(height: 90)),
                ],
              ),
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
    required bool grid,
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
  final bool rtl;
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

class _InstanceSection extends StatefulWidget {
  const _InstanceSection({
    required super.key,
    required this.owner,
    required this.group,
    required this.layout,
    required this.header,
  });
  final _InstanceGroupsState owner;
  final _InstanceGroup group;
  final _GroupGrid layout;
  final double header;

  @override
  State<_InstanceSection> createState() => _InstanceSectionState();
}

class _InstanceSectionState extends State<_InstanceSection>
    with SingleTickerProviderStateMixin {
  _InstanceGroup get group => widget.group;
  bool get open =>
      !group.leaving &&
      group.rows.isNotEmpty &&
      !widget.owner.folded.contains(group.name);
  late final _unfold = AnimationController(vsync: this, value: open ? 1 : 0)
    ..addStatusListener(_status);

  ScrollController? _slice;
  bool get _animate => !Motion.fadesOnly(context) && !context.disableAnimations;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (!_animate && _unfold.isAnimating) _unfold.value = open ? 1 : 0;
  }

  @override
  void didUpdateWidget(_InstanceSection oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (group.leaving &&
        !_unfold.isDismissed &&
        _unfold.status != AnimationStatus.reverse) {
      UnfoldMotion.run(_unfold, open: false, animate: _animate);
    }
  }

  void _status(AnimationStatus status) {
    if (status.isAnimating) return;
    _slice?.dispose();
    _slice = null;
    setState(() {});
  }

  @override
  void dispose() {
    _slice?.dispose();
    _unfold.dispose();
    super.dispose();
  }

  void _toggle() {
    final scroll = widget.owner.widget.controller;
    final animate = _animate;
    // Fold the visible slice under its pinned heading, not the first screen
    // of rows. Removing the scrolled-off prefix keeps the next group in place.
    if (open && scroll.offset > group.top && !_unfold.isAnimating) {
      if (animate) {
        _slice = ScrollController(
          initialScrollOffset: scroll.offset - group.top,
          keepScrollOffset: false,
        );
      }
      scroll.jumpTo(group.top);
    }
    setState(() {
      final folded = widget.owner.folded;
      if (!folded.remove(group.name)) folded.add(group.name);
      UnfoldMotion.run(_unfold, open: open, animate: animate);
    });
  }

  Widget _header(Color fill) {
    final colors = context.colorScheme;
    final empty = group.rows.isEmpty;
    final duration = _libraryDuration(context);
    final view = widget.owner.widget;
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onSecondaryTapUp:
          group.name.isEmpty ||
              view.archived ||
              view.selection != null ||
              view.locked
          ? null
          : (event) => view.onGroupMenu(group.name, event.globalPosition),
      child: SizedBox(
        height: widget.header,
        child: Semantics(
          header: true,
          expanded: empty ? null : open,
          child: ColoredBox(
            color: fill,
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
                        group.name.isEmpty ? t.library.ungrouped : group.name,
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
                        '${group.rows.length}',
                        key: ValueKey(group.rows.length),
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
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final owner = widget.owner;
    final rows = group.rows;
    final stride = widget.layout.stride;
    final height = widget.layout.computeMaxScrollOffset(rows.length);
    final moving = _unfold.isAnimating;
    final skipped = _slice?.initialScrollOffset ?? 0;
    final shown = moving
        ? (height - skipped).clamp(
            0.0,
            MediaQuery.sizeOf(context).height + stride,
          )
        : height;
    final grid = SliverPadding(
      padding: const EdgeInsets.symmetric(horizontal: 8),
      sliver: SliverGrid.builder(
        gridDelegate: widget.layout,
        itemCount: rows.length,
        itemBuilder: (_, index) {
          final row = rows[index];
          final opacity = widget.layout.opacity(index);
          final tile = _InstanceTile(owner: owner, row: row);
          return Padding(
            key: ValueKey(row.id),
            padding: const EdgeInsets.only(bottom: 8),
            child: IgnorePointer(
              ignoring: opacity < .5,
              child: Opacity(
                opacity: opacity,
                child: owner._moved.contains(row.id) && !group.entering
                    ? FadeTransition(opacity: owner._change, child: tile)
                    : tile,
              ),
            ),
          );
        },
      ),
    );
    final colors = context.colorScheme;
    final card = SurfaceLevel.card.colorOf(colors);
    final highlight = context.motionDuration(const Duration(milliseconds: 130));
    final animateHighlight =
        !Motion.fadesOnly(context) && highlight != Duration.zero;
    final Widget header = ValueListenableBuilder(
      valueListenable: owner._target,
      builder: (_, target, _) {
        final fill = target == group.name ? colors.primaryContainer : card;
        if (!animateHighlight) return _header(fill);
        return TweenAnimationBuilder<Color?>(
          tween: ColorTween(end: fill),
          duration: highlight,
          builder: (_, color, _) => _header(color ?? card),
        );
      },
    );
    final section = SliverPadding(
      padding: const EdgeInsets.only(bottom: 12),
      sliver: SliverClipRRect(
        borderRadius: AppRadius.xl,
        sliver: DecoratedSliver(
          decoration: BoxDecoration(color: card),
          sliver: SliverMainAxisGroup(
            slivers: [
              PinnedHeaderSliver(
                child: group.leaving ? IgnorePointer(child: header) : header,
              ),
              if (moving)
                // Only the first viewport moves. The settled grid remains lazy for long groups.
                SliverToBoxAdapter(
                  child: FoldFade(
                    progress: _unfold,
                    child: SizeTransition(
                      sizeFactor: _unfold,
                      alignment: Alignment.bottomCenter,
                      child: SizedBox(
                        height: shown,
                        child: IgnorePointer(
                          child: CustomScrollView(
                            primary: false,
                            controller: _slice,
                            physics: const NeverScrollableScrollPhysics(),
                            slivers: [grid],
                          ),
                        ),
                      ),
                    ),
                  ),
                )
              else if (open)
                SliverFadeTransition(opacity: owner._switch, sliver: grid),
            ],
          ),
        ),
      ),
    );
    return SliverLayoutBuilder(
      builder: (_, constraints) {
        group.top = constraints.precedingScrollExtent;
        group.bottom = group.top + widget.header + shown * _unfold.value;
        // A grid normally builds its first tile even when completely offscreen.
        final beyondCache =
            constraints.remainingCacheExtent <= 0 ||
            constraints.scrollOffset + constraints.cacheOrigin >=
                group.bottom - group.top;
        if (beyondCache &&
            !moving &&
            (owner._drag == null ||
                owner.groupOf(owner._drag!) != group.name)) {
          return SliverPadding(
            padding: EdgeInsets.only(bottom: group.bottom - group.top + 12),
          );
        }
        if (group.leaving) {
          return SliverFadeTransition(
            opacity: ReverseAnimation(owner._change),
            sliver: section,
          );
        }
        if (group.entering) {
          return SliverFadeTransition(opacity: owner._change, sliver: section);
        }
        return section;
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
