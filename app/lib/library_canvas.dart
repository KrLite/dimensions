part of 'main.dart';

class _LibraryToolbar extends StatelessWidget {
  factory _LibraryToolbar.instances({
    required Widget sections,
    required bool grid,
    required VoidCallback toggleGrid,
    required bool archived,
    required VoidCallback toggleArchive,
    required bool selecting,
    required VoidCallback? toggleSelect,
    required VoidCallback? trash,
  }) => _LibraryToolbar(
    sections: sections,
    grid: grid,
    toggleGrid: toggleGrid,
    buttons: [
      if (trash != null)
        IconButton(
          tooltip: t.library.trash,
          icon: const GlyphIcon(Tabler.trash, size: 20),
          onPressed: trash,
        ),
      IconButton(
        tooltip: archived ? t.common.allInstances : t.library.archived,
        icon: GlyphIcon(archived ? Tabler.arrowLeft : Tabler.archive, size: 20),
        isSelected: archived,
        onPressed: toggleArchive,
      ),
      IconButton(
        tooltip: selecting ? t.common.cancel : t.common.select,
        icon: selecting
            ? const GlyphIcon(Tabler.x, size: 20)
            : const GlyphIcon(Tabler.squareCheck, size: 20),
        isSelected: selecting,
        onPressed: toggleSelect,
      ),
    ],
  );

  const _LibraryToolbar({
    required this.sections,
    required this.grid,
    required this.toggleGrid,
    required this.buttons,
  });

  final Widget sections;
  final bool grid;
  final VoidCallback toggleGrid;
  final List<Widget> buttons;

  @override
  Widget build(BuildContext context) {
    final duration = _libraryDuration(
      context,
      const Duration(milliseconds: 170),
    );
    final tools = TonalButtonGroup(
      size: TonalButtonSize.bar,
      children: [
        ...buttons,
        IconButton(
          tooltip: grid ? t.library.listView : t.library.gridView,
          icon: AnimatedSwitcher(
            key: ValueKey(duration),
            duration: duration,
            child: GlyphIcon(
              grid ? Tabler.list : Tabler.layoutGrid,
              key: ValueKey(grid),
              size: 20,
            ),
          ),
          onPressed: toggleGrid,
        ),
      ],
    );
    return LayoutBuilder(
      builder: (_, size) {
        final compact = size.maxWidth < 390;
        final toolbar = Flex(
          direction: compact ? Axis.vertical : Axis.horizontal,
          mainAxisSize: MainAxisSize.min,
          mainAxisAlignment: MainAxisAlignment.spaceBetween,
          crossAxisAlignment: compact
              ? CrossAxisAlignment.end
              : CrossAxisAlignment.center,
          spacing: 8,
          children: [
            SizedBox(
              width: compact
                  ? size.maxWidth
                  : math.min(296, size.maxWidth - 148),
              child: sections,
            ),
            tools,
          ],
        );
        return Motion.fadesOnly(context)
            ? toolbar
            : MotionSize(
                duration: const Duration(milliseconds: 190),
                child: toolbar,
              );
      },
    );
  }
}

Duration _libraryDuration(
  BuildContext context, [
  Duration full = const Duration(milliseconds: 240),
]) => Motion.fadesOnly(context)
    ? const Duration(milliseconds: 110)
    : context.motionDuration(full);

// Keep at most one outgoing page. Reversing before the end reuses its live
// scroll position instead of attaching another view to the same controller.
class _LibrarySwap extends StatefulWidget {
  const _LibrarySwap({
    required this.child,
    this.backward = false,
    this.section,
    this.order,
    this.retain,
  });
  final int? order;
  final Widget? retain;
  final Widget child;
  final bool backward;
  final ResourceKind? section;

  @override
  State<_LibrarySwap> createState() => _LibrarySwapState();
}

class _LibrarySwapState extends State<_LibrarySwap>
    with SingleTickerProviderStateMixin {
  late final progress = AnimationController(vsync: this, value: 1);
  Widget? outgoing;
  double push = 0;
  bool backwards = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final duration = _libraryDuration(context);
    if (progress.isAnimating && progress.duration != duration) {
      progress.value = 1;
      outgoing = null;
    }
  }

  @override
  void didUpdateWidget(_LibrarySwap oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.child.key == oldWidget.child.key) return;
    final duration = _libraryDuration(context);
    if (duration == Duration.zero) {
      outgoing = null;
      progress.value = 1;
      return;
    }
    final reversing = outgoing?.key == widget.child.key;
    push = widget.section == oldWidget.section
        ? 0
        : (widget.section!.index - oldWidget.section!.index).sign.toDouble();
    backwards = widget.order == null
        ? widget.backward
        : widget.order! < oldWidget.order!;
    outgoing = oldWidget.child;
    progress.duration = duration;
    progress.forward(from: reversing ? 1 - progress.value : 0).whenComplete(() {
      if (mounted) setState(() => outgoing = null);
    });
  }

  @override
  void dispose() {
    progress.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final distance = Motion.fadesOnly(context)
        ? 0.0
        : backwards
        ? -24.0
        : 24.0;
    final sliding = push != 0 && !Motion.fadesOnly(context);
    final travel = sliding
        ? MediaQuery.sizeOf(context).width *
              (Directionality.of(context) == TextDirection.rtl ? -push : push)
        : 0.0;
    Widget page(Widget child, bool leaving, {bool hidden = false}) {
      final amount = leaving ? ReverseAnimation(progress) : progress;
      final result = ExcludeSemantics(
        excluding: leaving,
        child: ExcludeFocus(
          excluding: leaving,
          child: IgnorePointer(
            ignoring: leaving,
            child: FadeTransition(
              opacity: sliding
                  ? kAlwaysCompleteAnimation
                  : amount.drive(
                      CurveTween(
                        curve: const Interval(.32, 1, curve: Curves.easeInOut),
                      ),
                    ),
              child: AnimatedBuilder(
                animation: amount,
                child: child,
                builder: (context, body) {
                  final dx = sliding
                      ? travel *
                            ((leaving ? 0 : 1) -
                                Curves.easeInOutCubic.transform(progress.value))
                      : (leaving ? -distance : distance) *
                            (1 - Curves.easeOut.transform(amount.value));
                  return Transform.translate(
                    offset: Offset(dx, 0),
                    child: body,
                  );
                },
              ),
            ),
          ),
        ),
      );
      return KeyedSubtree(
        key: child.key,
        child: widget.retain == null
            ? result
            : Offstage(
                offstage: hidden,
                child: TickerMode(enabled: !hidden, child: result),
              ),
      );
    }

    final retained = widget.retain;
    // The inspector's rounded pane owns its clip, outside the content padding.
    // Only the archive transition needs to stay inside the list viewport.
    final clipArchive = widget.section != null && !sliding && outgoing != null;
    return Stack(
      clipBehavior: clipArchive ? Clip.hardEdge : Clip.none,
      fit: StackFit.expand,
      children: [
        if (retained != null &&
            retained.key != widget.child.key &&
            retained.key != outgoing?.key)
          page(retained, true, hidden: true),
        if (outgoing case final old?) page(old, true),
        page(widget.child, false),
      ],
    );
  }
}

class _ActionDock extends StatelessWidget {
  const _ActionDock({required this.actions});
  final Widget actions;

  @override
  Widget build(BuildContext context) {
    final duration = _libraryDuration(context);
    final fade = Motion.fadesOnly(context);
    final controls = AnimatedSwitcher(
      key: ValueKey(duration),
      duration: duration,
      switchInCurve: Curves.easeInOutCubic,
      switchOutCurve: Curves.easeInOutCubic,
      transitionBuilder: (child, animation) {
        if (fade || duration == Duration.zero) {
          return FadeTransition(opacity: animation, child: child);
        }
        final selecting = child.key == const ValueKey(true);
        return SlideTransition(
          position: Tween(
            begin: Offset(selecting ? -.38 : .38, 0),
            end: Offset.zero,
          ).animate(animation),
          child: FadeTransition(
            opacity: animation.drive(CurveTween(curve: const Interval(.45, 1))),
            child: child,
          ),
        );
      },
      // Only the incoming controls set the target size. Keep the trailing
      // edge pinned while the old controls fade out of the same pane.
      layoutBuilder: (current, previous) => Stack(
        alignment: Alignment.centerRight,
        clipBehavior: Clip.none,
        children: [
          for (final old in previous)
            Positioned(
              right: 0,
              child: IgnorePointer(child: ExcludeFocus(child: old)),
            ),
          ?current,
        ],
      ),
      child: FittedBox(
        key: ValueKey(actions is Wrap),
        fit: BoxFit.scaleDown,
        child: Padding(padding: const EdgeInsets.all(6), child: actions),
      ),
    );
    return FloatingPane(
      radius: const BorderRadius.all(Radius.circular(26)),
      child: duration == Duration.zero || fade
          ? controls
          : AnimatedSize(
              alignment: Alignment.centerRight,
              duration: duration,
              curve: Curves.easeInOutCubic,
              child: controls,
            ),
    );
  }
}

int _columns(double width) => math.max(1, (width - 8) ~/ 118);

class _GridSpace extends InheritedWidget {
  const _GridSpace(this.from, this.to, this.progress, {required super.child});

  final double from, to, progress;

  @override
  bool updateShouldNotify(_GridSpace oldWidget) =>
      from != oldWidget.from ||
      to != oldWidget.to ||
      progress != oldWidget.progress;
}

// Inspector motion already supplies a clock. Only animate changes to the
// window itself; the viewport and its hit targets must follow the OS immediately.
class _GridResize extends StatefulWidget {
  const _GridResize({
    required this.full,
    required this.compact,
    required this.inset,
    required this.child,
  });
  final double full, compact, inset;
  final Widget child;
  double get width => full + (compact - full) * inset;

  @override
  State<_GridResize> createState() => _GridResizeState();
}

class _GridResizeState extends State<_GridResize>
    with SingleTickerProviderStateMixin {
  late final resize = AnimationController(
    vsync: this,
    value: 1,
    duration: const Duration(milliseconds: 165),
  );
  late double from = widget.width;
  double get progress => Curves.easeOutCubic.transform(resize.value);

  @override
  void didUpdateWidget(_GridResize oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.inset != oldWidget.inset ||
        context.disableAnimations ||
        Motion.fadesOnly(context)) {
      if (resize.isAnimating) resize.value = 1;
      return;
    }
    if (widget.width == oldWidget.width) return;
    final previous = oldWidget.width;
    // Live resize sends new bounds every frame. Let a row wrap finish instead
    // of continually restarting its fade on the same side of a breakpoint.
    if (resize.isAnimating &&
        _columns(from) != _columns(previous) &&
        _columns(previous) == _columns(widget.width)) {
      return;
    }
    from += (previous - from) * progress;
    resize.forward(from: 0);
  }

  @override
  void dispose() {
    resize.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AnimatedBuilder(
    animation: resize,
    child: widget.child,
    builder: (_, child) => resize.isAnimating
        ? _GridSpace(from, widget.width, progress, child: child!)
        : _GridSpace(widget.full, widget.compact, widget.inset, child: child!),
  );
}

class _LibraryCanvas extends StatefulWidget {
  const _LibraryCanvas({
    required this.section,
    required this.archived,
    required this.inspector,
    this.workspace,
    required this.controls,
    required this.actions,
    required this.child,
  });

  final bool archived;
  final Widget? inspector, actions, workspace;
  final Widget controls, child;
  final ResourceKind section;

  @override
  State<_LibraryCanvas> createState() => _LibraryCanvasState();
}

class _LibraryCanvasState extends State<_LibraryCanvas>
    with TickerProviderStateMixin {
  late final dock = AnimationController(
    vsync: this,
    value: widget.actions == null ? 0 : 1,
  );
  late final visibility = dock.drive(CurveTween(curve: Curves.easeInOutCubic));
  late Widget? actions = widget.actions;
  late final split = AnimationController(
    vsync: this,
    value: widget.inspector == null ? 0 : 1,
  );
  late Widget? content = widget.inspector;
  Duration get _splitDuration =>
      _libraryDuration(context, const Duration(milliseconds: 295));

  void _settle() {
    actions = widget.actions;
    content = widget.inspector;
    dock.value = actions == null ? 0 : 1;
    split.value = content == null ? 0 : 1;
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final duration = _libraryDuration(context);
    if ((dock.isAnimating && dock.duration != duration) ||
        (split.isAnimating && split.duration != _splitDuration)) {
      _settle();
    }
  }

  @override
  void didUpdateWidget(_LibraryCanvas oldWidget) {
    super.didUpdateWidget(oldWidget);
    final dockChanged = (widget.actions == null) != (oldWidget.actions == null);
    final splitChanged =
        (widget.inspector == null) != (oldWidget.inspector == null);
    if (widget.actions != null) actions = widget.actions;
    if (widget.inspector != null) content = widget.inspector;
    if (!dockChanged && !splitChanged) return;
    final duration = _libraryDuration(context);
    if (duration == Duration.zero) {
      _settle();
      return;
    }
    if (dockChanged) {
      dock.duration = duration;
      if (widget.actions != null) {
        dock.forward();
      } else {
        dock.reverse().whenComplete(() {
          if (mounted && widget.actions == null) setState(() => actions = null);
        });
      }
    }
    if (!splitChanged) return;
    split.duration = _splitDuration;
    if (widget.inspector != null) {
      split.forward();
    } else {
      split.reverse().whenComplete(() {
        if (mounted && widget.inspector == null) setState(() => content = null);
      });
    }
  }

  @override
  void dispose() {
    dock.dispose();
    split.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final reduced = Motion.fadesOnly(context);
    final body = Stack(
      fit: StackFit.expand,
      children: [
        Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: 12,
          children: [
            widget.controls,
            Expanded(
              child: _LibrarySwap(
                backward: !widget.archived,
                section: widget.section,
                child: KeyedSubtree(
                  key: ValueKey((widget.section, widget.archived)),
                  child: widget.child,
                ),
              ),
            ),
          ],
        ),
        if (actions case final group?)
          Positioned(
            bottom: 16,
            left: 0,
            right: 0,
            child: Align(
              alignment: Alignment.bottomRight,
              child: ExcludeSemantics(
                excluding: widget.actions == null,
                child: ExcludeFocus(
                  excluding: widget.actions == null,
                  child: IgnorePointer(
                    ignoring: widget.actions == null,
                    child: LiquidGlassFade(
                      opacity: visibility,
                      child: SlideTransition(
                        position: Tween(
                          begin: reduced ? Offset.zero : const Offset(.17, 0),
                          end: Offset.zero,
                        ).animate(visibility),
                        child: _ActionDock(actions: group),
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
      ],
    );
    return LayoutBuilder(
      builder: (context, bounds) {
        final width = bounds.maxWidth;
        final height = bounds.maxHeight - 16;
        final narrow = width < 576;
        final panel = narrow ? width : (width - 380).clamp(330.0, 440.0);
        final inspector = content == null
            ? null
            : ExcludeFocus(
                excluding: widget.inspector == null,
                child: IgnorePointer(
                  ignoring: widget.inspector == null,
                  child: LiquidGlassFade(
                    opacity: reduced ? split : kAlwaysCompleteAnimation,
                    child: FloatingPane(
                      radius: AppRadius.xl,
                      child: RepaintBoundary(
                        child: Container(
                          width: panel,
                          height: height,
                          color: LiquidGlassScope.of(context)
                              ? const Color(0xFF000000).withValues(
                                  alpha:
                                      context.colorScheme.brightness ==
                                          Brightness.dark
                                      ? .24
                                      : .055,
                                )
                              : const Color(0x00000000),
                          padding: const EdgeInsets.all(14),
                          child: _LibrarySwap(child: content!),
                        ),
                      ),
                    ),
                  ),
                ),
              );
        return AnimatedBuilder(
          animation: split,
          child: _InspectorDeck(
            library: body,
            page: widget.workspace,
            pageWidth: narrow ? width : width - panel - 16,
          ),
          builder: (context, child) {
            final inset = reduced
                ? (widget.inspector == null ? 0.0 : 1.0)
                : Curves.easeInOutCubic.transform(split.value);
            return Stack(
              fit: StackFit.expand,
              clipBehavior: Clip.none,
              children: [
                Positioned(
                  left: narrow ? 0 : inset * (panel + 16),
                  right: 0,
                  top: 0,
                  bottom: 0,
                  child: ExcludeFocus(
                    excluding:
                        narrow &&
                        widget.inspector != null &&
                        widget.workspace == null,
                    child: IgnorePointer(
                      ignoring:
                          narrow &&
                          widget.inspector != null &&
                          widget.workspace == null,
                      child: Opacity(
                        opacity: narrow && widget.workspace == null
                            ? 1 - (reduced ? split.value : inset)
                            : 1,
                        child: _GridResize(
                          full: width,
                          compact: narrow ? width : width - panel - 16,
                          inset: inset,
                          child: child!,
                        ),
                      ),
                    ),
                  ),
                ),
                if (inspector != null)
                  Positioned(
                    left: reduced ? 0 : (inset - 1) * (panel + 16),
                    top: 0,
                    child: Offstage(
                      offstage: narrow && widget.workspace != null,
                      child: inspector,
                    ),
                  ),
              ],
            );
          },
        );
      },
    );
  }
}
