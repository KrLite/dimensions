part of 'main.dart';

const _homeIcon = Glyph([
  GlyphPath(
    'M3 10 L10.5 3.8 Q12 2.6 13.5 3.8 L21 10 V18.5 Q21 21 18.5 21 H15 V14 H9 V21 H5.5 Q3 21 3 18.5 Z',
    role: GlyphRole.line,
  ),
]);
const _libraryIcon = Glyph([
  GlyphBox(3, 3, 10, 10, 2, role: GlyphRole.line),
  GlyphBox(14, 3, 21, 10, 2, role: GlyphRole.line),
  GlyphBox(3, 14, 10, 21, 2, role: GlyphRole.line),
  GlyphBox(14, 14, 21, 21, 2, role: GlyphRole.line),
]);

const _activity = Glyph([
  GlyphPolyline([
    GlyphVertex(2, 12),
    GlyphVertex(6, 12),
    GlyphVertex(9, 4, .8),
    GlyphVertex(14, 20, .8),
    GlyphVertex(17, 12),
    GlyphVertex(22, 12),
  ], role: GlyphRole.line),
]);
const _settings = Glyph([
  GlyphPath('M3 7 H6 M12 7 H21 M3 17 H12 M18 17 H21', role: GlyphRole.line),
  GlyphCircle(9, 7, 3, role: GlyphRole.line),
  GlyphCircle(15, 17, 3, role: GlyphRole.line),
]);

enum _Tool {
  accounts,
  downloads,
  settings;

  String get label => switch (this) {
    accounts => t.navigation.accounts,
    downloads => t.navigation.downloads,
    settings => t.common.settings,
  };
}

const _drawerHeaderHeight = 54.0;

class _ToolDrawer extends StatelessWidget {
  const _ToolDrawer({
    required this.tool,
    required this.transfers,
    required this.close,
    required this.background,
    required this.child,
  });
  final _Tool? tool;
  final DownloadManager transfers;
  final Widget background;
  final VoidCallback close;
  final Widget? child;

  @override
  Widget build(BuildContext context) {
    final current = tool;
    final dismiss = t.common.close;
    final fade = Motion.fadesOnly(context);
    return AnimatedSwitcher(
      layoutBuilder: (current, outgoing) {
        final covered =
            current != null ||
            outgoing.isNotEmpty ||
            ModalRoute.isCurrentOf(context) == false;
        return Stack(
          fit: StackFit.expand,
          children: [
            ExcludeFocus(excluding: covered, child: background),
            ...outgoing,
            ?current,
          ],
        );
      },
      duration: fade
          ? const Duration(milliseconds: 100)
          : context.motionDuration(const Duration(milliseconds: 220)),
      reverseDuration: fade
          ? const Duration(milliseconds: 90)
          : context.motionDuration(const Duration(milliseconds: 150)),
      switchInCurve: Curves.easeOutCubic,
      switchOutCurve: Curves.easeInCubic,
      transitionBuilder: (panel, animation) => Stack(
        fit: StackFit.expand,
        children: [
          AnimatedModalBarrier(
            color: ColorTween(
              begin: const Color(0x00000000),
              end: const Color(0x38000000),
            ).animate(animation),
            onDismiss: close,
            semanticsLabel: dismiss,
          ),
          Align(
            alignment: Alignment.centerRight,
            child: fade
                ? FadeTransition(opacity: animation, child: panel)
                : SlideTransition(
                    position: Tween(
                      begin: const Offset(1, 0),
                      end: Offset.zero,
                    ).animate(animation),
                    child: RepaintBoundary(child: panel),
                  ),
          ),
        ],
      ),
      child: current == null
          ? null
          : FocusScope(
              autofocus: true,
              child: Semantics(
                scopesRoute: true,
                namesRoute: true,
                label: current.label,
                explicitChildNodes: true,
                child: SizedBox(
                  width: (MediaQuery.sizeOf(context).width * .48).clamp(
                    408.0,
                    560.0,
                  ),
                  child: SideSheet(
                    builder: (context) => _panel(context, current, dismiss),
                  ),
                ),
              ),
            ),
    );
  }

  Widget _panel(BuildContext context, _Tool current, String dismiss) {
    final header = Padding(
      padding: const EdgeInsets.fromLTRB(20, 12, 14, 8),
      child: Row(
        children: [
          Text(
            current.label,
            style: AppTextStyle.title2.of(context, emphasized: true),
          ),
          Expanded(
            child: current == _Tool.downloads
                ? Padding(
                    padding: const EdgeInsets.only(left: 18, right: 10),
                    child: DownloadProgress(manager: transfers),
                  )
                : const SizedBox.shrink(),
          ),
          _DismissButton(onPressed: close, label: dismiss),
        ],
      ),
    );
    final settings = current == _Tool.settings;
    final body = LiquidGlassScope(
      enabled: settings,
      quality: LiquidGlassQuality.standard,
      child: LiquidGlassHost(enabled: settings, child: child!),
    );
    if (current == _Tool.accounts) {
      return Column(
        children: [
          header,
          Expanded(child: FadedScroll(child: body)),
        ],
      );
    }
    return _DrawerEdge(key: ValueKey(current), header: header, body: body);
  }
}

class _DrawerEdge extends StatefulWidget {
  const _DrawerEdge({super.key, required this.header, required this.body});
  final Widget header;
  final Widget body;

  @override
  State<_DrawerEdge> createState() => _DrawerEdgeState();
}

class _DrawerEdgeState extends State<_DrawerEdge> {
  final _amount = ValueNotifier<double>(0);

  @override
  void dispose() {
    _amount.dispose();
    super.dispose();
  }

  bool _track(ScrollMetrics metrics, int depth) {
    if (depth == 0 && metrics.axis == Axis.vertical) {
      _amount.value = (metrics.extentBefore / 32).clamp(0.0, 1.0);
    }
    return false;
  }

  // Flatten both ends of the ramp. Keep the title legible without a solid
  // strip, and let the tail disappear well below the toolbar's hit area.
  static double _opacity(double t) {
    final smooth = t * t * (3 - 2 * t);
    return 1 - smooth * smooth;
  }

  @override
  Widget build(BuildContext context) {
    final surface = SurfaceLevel.page.colorOf(context.colorScheme);
    return Stack(
      fit: StackFit.expand,
      children: [
        NotificationListener<ScrollMetricsNotification>(
          onNotification: (n) => _track(n.metrics, n.depth),
          child: NotificationListener<ScrollUpdateNotification>(
            onNotification: (n) => _track(n.metrics, n.depth),
            child: RepaintBoundary(child: widget.body),
          ),
        ),
        Positioned(
          top: 0,
          left: 0,
          right: 0,
          height: _drawerHeaderHeight + 40,
          child: IgnorePointer(
            child: FadeTransition(
              opacity: Animation<double>.fromValueListenable(_amount),
              child: DecoratedBox(
                decoration: BoxDecoration(
                  gradient: LinearGradient(
                    begin: Alignment.topCenter,
                    end: Alignment.bottomCenter,
                    colors: [
                      for (var i = 0; i <= 24; i++)
                        surface.withValues(alpha: _opacity(i / 24)),
                    ],
                  ),
                ),
              ),
            ),
          ),
        ),
        Positioned(
          top: 0,
          left: 0,
          right: 0,
          height: _drawerHeaderHeight,
          child: Listener(
            behavior: HitTestBehavior.opaque,
            child: widget.header,
          ),
        ),
      ],
    );
  }
}

class _DismissButton extends StatelessWidget {
  const _DismissButton({
    required this.label,
    required this.onPressed,
    this.color,
  });
  final String label;
  final VoidCallback onPressed;
  final Color? color;
  @override
  Widget build(BuildContext context) => Tooltip(
    message: label,
    child: Semantics(
      label: label,
      child: PressSurface(
        onPressed: onPressed,
        shape: AppShape.full,
        fill: const Color(0x00000000),
        ringColor: color,
        child: SizedBox.square(
          dimension: 34,
          child: Center(
            child: GlyphIcon(
              Glyphs.close,
              size: 18,
              color: color ?? context.colorScheme.onSurfaceVariant,
            ),
          ),
        ),
      ),
    ),
  );
}

// Both pages share a single position, including when a click reverses a slide.
class _WorkspaceDeck extends StatelessWidget {
  const _WorkspaceDeck({
    required this.current,
    required this.session,
    required this.pages,
    required this.onEnd,
  });
  final VoidCallback onEnd;
  final LauncherPage current;
  final Widget? session;
  final List<Widget> pages;

  @override
  Widget build(BuildContext context) {
    final duration = _libraryDuration(context);
    final reduced = Motion.fadesOnly(context);
    return Stack(
      fit: StackFit.expand,
      children: [
        TweenAnimationBuilder<double>(
          tween: Tween(end: session == null ? 1 : 0),
          onEnd: onEnd,
          duration: duration,
          curve: Curves.easeInOut,
          builder: (_, value, child) => Visibility(
            visible: value > 0,
            maintainState: true,
            child: ExcludeFocus(
              excluding: session != null,
              child: IgnorePointer(
                ignoring: session != null,
                child: Opacity(opacity: value, child: child),
              ),
            ),
          ),
          child: TweenAnimationBuilder<double>(
            tween: Tween(end: current.index.toDouble()),
            onEnd: onEnd,
            duration: context.motionDuration(const Duration(milliseconds: 235)),
            curve: Curves.easeOutCubic,
            builder: (context, position, _) => Stack(
              fit: StackFit.expand,
              children: [
                for (final (index, page) in pages.indexed)
                  TweenAnimationBuilder<double>(
                    tween: Tween(end: current.index == index ? 1 : 0),
                    duration: reduced ? duration : Duration.zero,
                    builder: (_, opacity, child) => Visibility(
                      visible: reduced
                          ? opacity > 0
                          : (index - position).abs() < 1,
                      maintainState: true,
                      child: Opacity(
                        opacity: reduced ? opacity : 1,
                        child: child,
                      ),
                    ),
                    child: ExcludeFocus(
                      excluding: current.index != index,
                      child: IgnorePointer(
                        ignoring: current.index != index,
                        child: FractionalTranslation(
                          translation: reduced
                              ? Offset.zero
                              : Offset(index - position, 0),
                          child: RepaintBoundary(child: page),
                        ),
                      ),
                    ),
                  ),
              ],
            ),
          ),
        ),
        Positioned.fill(
          top: 64,
          child: AnimatedSwitcher(
            duration: duration,
            layoutBuilder: (current, previous) => Stack(
              fit: StackFit.expand,
              children: [
                for (final old in previous)
                  IgnorePointer(child: ExcludeFocus(child: old)),
                ?current,
              ],
            ),
            transitionBuilder: (child, animation) => FadeTransition(
              opacity: animation,
              child: SlideTransition(
                position:
                    Tween(
                          begin: reduced ? Offset.zero : const Offset(.04, 0),
                          end: Offset.zero,
                        )
                        .chain(CurveTween(curve: Curves.easeOutCubic))
                        .animate(animation),
                child: child,
              ),
            ),
            child: session,
          ),
        ),
      ],
    );
  }
}

class _LibrarySearch extends ChangeNotifier {
  final controller = TextEditingController();
  final focus = FocusNode();
  bool _expanded = false;
  bool get expanded => _expanded;

  void open() {
    if (_expanded) {
      focus.requestFocus();
      return;
    }
    _expanded = true;
    notifyListeners();
    // Request only on explicit open, after the field enters the focus tree.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (_expanded && focus.parent != null) focus.requestFocus();
    });
  }

  void close() {
    focus.unfocus();
    controller.clear();
    if (!_expanded) return;
    _expanded = false;
    notifyListeners();
  }

  @override
  void dispose() {
    controller.dispose();
    focus.dispose();
    super.dispose();
  }
}

class _TitleBar extends StatelessWidget {
  const _TitleBar({
    required this.account,
    required this.downloadTarget,
    required this.transfers,
    required this.search,
    required this.tabs,
    required this.go,
    required this.showTool,
    required this.overArtwork,
  });
  final GlobalKey downloadTarget;
  final _LibrarySearch search;
  final Widget account;
  final DownloadManager transfers;
  final bool overArtwork;
  static final _frost = ImageFilter.blur(sigmaX: 10, sigmaY: 10);
  final ValueChanged<_Tool> showTool;
  final SessionTabs tabs;
  final ValueChanged<SessionDestination> go;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final navigation = overArtwork
        ? theme.copyWith(
            colorScheme: colors.copyWith(
              primary: Color.lerp(
                colors.primaryFixed,
                Colors.white,
                .55,
              )!.withValues(alpha: .74),
              onPrimary: Color.lerp(Colors.black, colors.primaryFixed, .12),
              secondaryContainer: Colors.black.withValues(alpha: .52),
              onSurfaceVariant: const Color(0xffffffff),
            ),
          )
        : theme;
    final pages = [
      (LauncherPage.home, t.navigation.home),
      (LauncherPage.library, t.navigation.instanceLibrary),
      if (tabs.page == LauncherPage.projects) (LauncherPage.projects, 'Gradle'),
    ];
    final library = tabs.page == LauncherPage.library;
    // Reserve the same space on both pages so opening search never moves the tabs.
    final actionsWidth = (MediaQuery.sizeOf(context).width / 2 - 144).clamp(
      224.0,
      280.0,
    );
    return SizedBox(
      height: 38,
      child: NavigationToolbar(
        leading: const SizedBox(width: 92),
        middleSpacing: 8,
        middle: FittedBox(
          fit: BoxFit.scaleDown,
          child: Theme(
            data: navigation,
            child: ConnectedButtonGroup(
              children: [
                for (final (page, label) in pages)
                  ConnectedButton(
                    selected: tabs.page == page,
                    first: page == pages.first.$1,
                    last: page == pages.last.$1,
                    outer: 19,
                    inner: 6,
                    background: overArtwork
                        ? const Color(0x00000000)
                        : colors.choiceFill(false, solid: true),
                    semanticLabel: label,
                    onTap: () => go(page),
                    builder: (color) {
                      final content = Container(
                        height: 38,
                        constraints: const BoxConstraints(minWidth: 80),
                        alignment: Alignment.center,
                        padding: const EdgeInsets.symmetric(horizontal: 19),
                        child: Row(
                          mainAxisSize: MainAxisSize.min,
                          spacing: 7,
                          children: [
                            GlyphIcon(
                              switch (page) {
                                LauncherPage.home => _homeIcon,
                                LauncherPage.library => _libraryIcon,
                                LauncherPage.projects => _terminal,
                              },
                              size: 17,
                              color: color,
                            ),
                            Text(
                              label,
                              style: AppTextStyle.subheadline
                                  .of(context, emphasized: true)
                                  .copyWith(color: color),
                            ),
                          ],
                        ),
                      );
                      // Filter inside the raised button's animated clip, after
                      // the adjacent button and its text have been painted.
                      if (!overArtwork || tabs.page == page) {
                        return content;
                      }
                      return BackdropFilter(
                        filter: _frost,
                        child: ColoredBox(
                          color: navigation.colorScheme.secondaryContainer,
                          child: content,
                        ),
                      );
                    },
                  ),
              ],
            ),
          ),
        ),
        trailing: Padding(
          padding: const EdgeInsets.only(right: 14),
          child: LiquidGlassGroup(
            child: _TitleActions(
              width: actionsWidth,
              library: library,
              search: search,
              child: TonalButtonTheme(
                glass: true,
                size: TonalButtonSize.section,
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  spacing: 8,
                  children: [
                    _LiveSessions(tabs: tabs, go: go),
                    TonalButtonGroup(
                      size: TonalButtonSize.section,
                      children: [
                        for (final tool in _Tool.values)
                          IconButton(
                            tooltip: tool.label,
                            icon: tool == _Tool.downloads
                                ? ListenableBuilder(
                                    key: downloadTarget,
                                    listenable: transfers,
                                    builder: (context, child) => Stack(
                                      clipBehavior: Clip.none,
                                      children: [
                                        child!,
                                        if (transfers.busy || tabs.preparing)
                                          Positioned(
                                            right: -2,
                                            top: -1,
                                            child: DecoratedBox(
                                              decoration: BoxDecoration(
                                                shape: BoxShape.circle,
                                                color:
                                                    context.colorScheme.primary,
                                              ),
                                              child: const SizedBox.square(
                                                dimension: 6,
                                              ),
                                            ),
                                          ),
                                      ],
                                    ),
                                    child: const GlyphIcon(downloadGlyph),
                                  )
                                : tool == _Tool.accounts
                                ? account
                                : const GlyphIcon(_settings),
                            onPressed: () => showTool(tool),
                          ),
                      ],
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
}

class _TitleLayer extends StatelessWidget {
  const _TitleLayer({required this.enabled, this.opacity, required this.child});
  final bool enabled;
  final double? opacity;
  final Widget child;

  @override
  Widget build(BuildContext context) => ExcludeFocus(
    excluding: !enabled,
    child: ExcludeSemantics(
      excluding: !enabled,
      child: IgnorePointer(
        ignoring: !enabled,
        child: opacity == null
            ? child
            : LiquidGlassFade(
                opacity: AlwaysStoppedAnimation(opacity!),
                child: child,
              ),
      ),
    ),
  );
}

class _TitleActions extends StatelessWidget {
  const _TitleActions({
    required this.width,
    required this.library,
    required this.search,
    required this.child,
  });
  final double width;
  final bool library;
  final _LibrarySearch search;
  final Widget child;

  @override
  Widget build(BuildContext context) => SizedBox(
    width: width,
    child: ListenableBuilder(
      listenable: search,
      child: FittedBox(
        fit: BoxFit.scaleDown,
        child: SizedBox(height: 38, child: child),
      ),
      builder: (context, actions) {
        final height = TonalButtonSize.section.button;
        final slot = width - height - _cancelGap;
        // Keep the editor at its final width while the glass reveals it.
        final field = OverflowBox(
          alignment: Alignment.centerLeft,
          minWidth: slot,
          maxWidth: slot,
          child: SearchField(
            height: height,
            controller: search.controller,
            focusNode: search.focus,
            hintText: t.library.searchInstances,
            autocorrect: false,
          ),
        );
        return _SearchMorph(
          open: search.expanded,
          builder: (frame) {
            final covered = library && (search.expanded || frame.actions < 1);
            return CustomMultiChildLayout(
              delegate: _TitleActionsLayout(library ? frame.growth : 0),
              children: [
                LayoutId(
                  id: _TitleSlot.actions,
                  child: _TitleLayer(
                    enabled: !covered,
                    opacity: library ? frame.actions * frame.opacity : 1,
                    child: actions!,
                  ),
                ),
                LayoutId(
                  id: _TitleSlot.search,
                  child: TweenAnimationBuilder<double>(
                    tween: Tween(end: library ? 1 : 0),
                    duration: search.expanded
                        ? Duration.zero
                        : Motion.fadesOnly(context)
                        ? const Duration(milliseconds: 110)
                        : context.motionDuration(
                            const Duration(milliseconds: 160),
                          ),
                    builder: (_, visibility, child) =>
                        !library && visibility == 0
                        ? const SizedBox.shrink()
                        : _TitleLayer(
                            enabled: library,
                            opacity: visibility * frame.opacity,
                            child: child!,
                          ),
                    child: _TitleSearchField(
                      search: search,
                      slot: slot,
                      frame: library ? frame : const _SearchFrame.atRest(false),
                      field: field,
                    ),
                  ),
                ),
              ],
            );
          },
        );
      },
    ),
  );
}

class _SearchFrame {
  const _SearchFrame({
    required this.growth,
    required this.actions,
    required this.glyph,
    required this.content,
    required this.cancel,
    this.lift = 0,
    this.opacity = 1,
  });

  const _SearchFrame.atRest(bool open, {double opacity = 1})
    : this(
        growth: open ? 1 : 0,
        actions: open ? 0 : 1,
        glyph: open ? 0 : 1,
        content: open ? 1 : 0,
        cancel: open ? 1 : 0,
        opacity: opacity,
      );

  final double growth, actions, glyph, content, cancel, lift, opacity;
}

class _SearchMorph extends StatefulWidget {
  const _SearchMorph({required this.open, required this.builder});
  final bool open;
  final Widget Function(_SearchFrame frame) builder;

  @override
  State<_SearchMorph> createState() => _SearchMorphState();
}

class _SearchMorphState extends State<_SearchMorph>
    with SingleTickerProviderStateMixin {
  static final _open = SpringDescription.withDampingRatio(
    mass: 1,
    stiffness: 390,
    ratio: .75,
  );
  static final _close = SpringDescription.withDampingRatio(
    mass: 1,
    stiffness: 241,
    ratio: .77,
  );
  late final _clock = AnimationController(
    vsync: this,
    value: 1,
    animationBehavior: AnimationBehavior.preserve,
  );
  late _SearchFrame _from;
  late ScrollSpringSimulation _spring;
  double _delay = 0;
  bool _fade = false;
  bool _off = false;

  double get _time => _clock.value * _clock.duration!.inMilliseconds / 1000;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final fade = Motion.fadesOnly(context);
    final off = context.disableAnimations && !fade;
    if (fade != _fade || off != _off) {
      _fade = fade;
      _off = off;
      _clock.value = 1;
    }
  }

  @override
  void didUpdateWidget(_SearchMorph oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.open == oldWidget.open || _off) return;
    _from = _frame(oldWidget.open);
    if (!_fade) {
      // A reversal inherits the moving edge's velocity, not a new press delay.
      final moving = _clock.isAnimating && _time > _delay;
      final velocity = moving ? _spring.dx(_time - _delay) : 0.0;
      _spring = ScrollSpringSimulation(
        widget.open ? _open : _close,
        _from.growth,
        widget.open ? 1 : 0,
        velocity,
      );
      _delay = widget.open && !moving ? .05 : 0;
    }
    _clock.duration = Duration(
      milliseconds: _fade
          ? 160
          : widget.open
          ? 500
          : 750,
    );
    _clock.forward(from: 0);
  }

  _SearchFrame _frame(bool open) {
    if (_clock.isCompleted) return _SearchFrame.atRest(open);
    final t = _time;
    double step(
      double from,
      double to,
      double start,
      double end, [
      Curve curve = Curves.linear,
    ]) =>
        from +
        (to - from) *
            curve.transform(((t - start) / (end - start)).clamp(0.0, 1.0));
    if (_fade) {
      return t < .08
          ? _SearchFrame.atRest(
              _from.growth == 1,
              opacity: step(_from.opacity, 0, 0, .08),
            )
          : _SearchFrame.atRest(open, opacity: step(0, 1, .08, .16));
    }
    final growth = _spring.x(math.max(0, t - _delay));
    if (open) {
      return _SearchFrame(
        growth: growth,
        actions: step(_from.actions, 0, 0, .05),
        glyph: step(_from.glyph, 0, 0, .03),
        content: step(_from.content, 1, .07, .22),
        cancel: step(_from.cancel, 1, .08, .2),
        lift: step(
          step(_from.lift, 1, .02, .12, Curves.easeOut),
          0,
          .16,
          .29,
          Curves.easeInOut,
        ),
      );
    }
    return _SearchFrame(
      growth: growth,
      actions: step(_from.actions, 1, .21, .29),
      glyph: step(_from.glyph, 1, .33, .45),
      content: step(_from.content, 0, 0, .04),
      cancel: step(_from.cancel, 0, .11, .2),
      lift: step(_from.lift, 0, 0, .1) + .8 * riseAndFall(t - .25, .26, 18),
    );
  }

  @override
  Widget build(BuildContext context) => AnimatedBuilder(
    animation: _clock,
    builder: (_, _) => widget.builder(_frame(widget.open)),
  );

  @override
  void dispose() {
    _clock.dispose();
    super.dispose();
  }
}

const _cancelGap = 12.0;

class _TitleSearchField extends StatelessWidget {
  const _TitleSearchField({
    required this.search,
    required this.slot,
    required this.frame,
    required this.field,
  });
  final _LibrarySearch search;
  final double slot;
  final _SearchFrame frame;
  final Widget field;

  static Widget _reveal(double opacity, Widget child) {
    final sigma = 6 * (1 - opacity);
    return Opacity(
      opacity: opacity,
      child: ImageFiltered(
        enabled: sigma > 0 && opacity > 0,
        imageFilter: ImageFilter.blur(sigmaX: sigma, sigmaY: sigma),
        child: child,
      ),
    );
  }

  Widget _contents() => Stack(
    alignment: Alignment.center,
    children: [
      if (search.expanded || frame.content > 0)
        Positioned.fill(
          child: _TitleLayer(
            enabled: search.expanded,
            child: _reveal(frame.content, field),
          ),
        ),
      if (frame.glyph > 0)
        _TitleLayer(
          enabled: !search.expanded,
          child: TonalButtonTheme(
            grouped: true,
            size: TonalButtonSize.section,
            child: IconButton(
              tooltip: t.library.searchInstances,
              icon: _reveal(frame.glyph, const GlyphIcon(Glyphs.search)),
              onPressed: search.open,
            ),
          ),
        ),
    ],
  );

  Widget _cancel(bool elastic) => _TitleLayer(
    enabled: search.expanded && frame.cancel > 0,
    child: ElasticPress(
      enabled: elastic,
      child: TonalButtonTheme(
        size: TonalButtonSize.section,
        child: IconButton(
          tooltip: t.common.close,
          icon: _reveal(frame.cancel, const GlyphIcon(Glyphs.close)),
          onPressed: search.close,
        ),
      ),
    ),
  );

  @override
  Widget build(BuildContext context) {
    final colors = context.colorScheme;
    final height = TonalButtonSize.section.button;
    final travel = height + _cancelGap;
    final growth = frame.growth;
    final fieldWidth = height + (slot - height) * growth;
    final swell = ElasticPress.growthOf(fieldWidth);
    final lift = frame.lift * swell;
    final elastic = !context.disableAnimations;
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.escape): search.close,
      },
      child: TextFieldTapRegion(
        child: GooSurface(
          glass: LiquidGlassStyle.regular(colors),
          color: SurfaceLevel.floatingOf(colors).colorOf(colors),
          child: Stack(
            clipBehavior: Clip.none,
            children: [
              Positioned.fill(
                right: travel,
                child: Transform.scale(
                  scale: 1 + lift,
                  child: ElasticPress(
                    enabled: elastic,
                    // The tap and the morph share one press-sized swell.
                    maxGrowth: fieldWidth * (swell - lift) / (1 + lift),
                    child: GooPane(
                      child: ClipRSuperellipse(
                        borderRadius: AppRadius.full,
                        child: _contents(),
                      ),
                    ),
                  ),
                ),
              ),
              // Its center starts at the field's end cap. Both outlines are
              // sampled by GooSurface, so the neck follows the moving edge.
              if (growth > 0)
                Positioned(
                  right: 0,
                  top: 0,
                  width: height,
                  height: height,
                  child: Transform.translate(
                    offset: Offset(
                      fieldWidth * lift / 2 - travel * (1 - growth),
                      0,
                    ),
                    child: Transform.scale(
                      scale:
                          growth *
                          (1 + frame.lift * ElasticPress.growthOf(height)),
                      child: _cancel(elastic),
                    ),
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }
}

enum _TitleSlot { actions, search }

// Measure only the uncovered controls. They stay outside the goo surface:
// even a transparent GooPane contributes its outline to the shared glass.
class _TitleActionsLayout extends MultiChildLayoutDelegate {
  _TitleActionsLayout(this.growth);
  final double growth;

  @override
  void performLayout(Size size) {
    final height = TonalButtonSize.section.button;
    final room = size.width - height - 8;
    final actions = layoutChild(
      _TitleSlot.actions,
      BoxConstraints.loose(Size(room, size.height)),
    );
    positionChild(
      _TitleSlot.actions,
      Offset(size.width - actions.width, (size.height - actions.height) / 2),
    );
    final start = room - actions.width;
    final collapsed = 2 * height + _cancelGap;
    layoutChild(
      _TitleSlot.search,
      BoxConstraints.tightFor(
        width: collapsed + (size.width - collapsed) * growth,
        height: height,
      ),
    );
    positionChild(
      _TitleSlot.search,
      Offset(start * (1 - growth), (size.height - height) / 2),
    );
  }

  @override
  bool shouldRelayout(_TitleActionsLayout oldDelegate) =>
      growth != oldDelegate.growth;
}

class _LiveSessions extends StatefulWidget {
  const _LiveSessions({required this.tabs, required this.go});
  final SessionTabs tabs;
  final ValueChanged<SessionDestination> go;
  @override
  State<_LiveSessions> createState() => _LiveSessionsState();
}

class _LiveSessionsState extends State<_LiveSessions> {
  // The menu is a separate route. Keep it current while launches progress.
  final revision = ValueNotifier(0);
  @override
  void didUpdateWidget(_LiveSessions oldWidget) {
    super.didUpdateWidget(oldWidget);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) revision.value++;
    });
  }

  @override
  void dispose() {
    revision.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final label = t.navigation.liveStatus;
    final count = widget.tabs.sessions.length;
    final colors = context.colorScheme;
    final failed = widget.tabs.sessions.values.any((s) => s.failure != null);
    final active = widget.tabs.focused != null;
    final ink = failed
        ? colors.error
        : active
        ? colors.primary
        : colors.onSurface;
    void open() => _openMenu(context, label, _menu);
    return Tooltip(
      message: label,
      child: Semantics(
        label: label,
        child: TonalButtonGroup(
          size: TonalButtonSize.section,
          children: [
            if (count == 0)
              IconButton(onPressed: open, icon: const GlyphIcon(_activity))
            else
              TextButton(
                onPressed: open,
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  spacing: 4,
                  children: [
                    GlyphIcon(_activity, size: 20, color: ink),
                    Text(
                      count > 99 ? '99+' : '$count',
                      style: AppTextStyle.footnote
                          .of(context, emphasized: true)
                          .copyWith(color: ink),
                    ),
                  ],
                ),
              ),
          ],
        ),
      ),
    );
  }

  Widget _menu(BuildContext context) => ValueListenableBuilder(
    valueListenable: revision,
    builder: (context, _, _) {
      final sessions = widget.tabs.sessions.values;
      return PopupMenu(
        items: [
          if (sessions.isEmpty)
            PopupMenuItem(label: t.navigation.noActiveSessions),
          for (final s in sessions)
            PopupMenuItem(
              label: s.title,
              subtitle: s.indicator,
              checked: widget.tabs.focused == s,
              onPressed: () {
                if (mounted && widget.tabs.isCurrent(s)) widget.go(s);
              },
            ),
        ],
      );
    },
  );
}
