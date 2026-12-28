part of 'main.dart';

ThemeData _theme(Brightness brightness) => ThemeData(
  colorScheme: seededColorScheme(
    seedColor: const Color(0xff5444d6),
    brightness: brightness,
  ),
);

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
const _download = Glyph([
  GlyphPath(
    'M12 3 V15 M7 10 L12 15 L17 10 M4 15 V18 Q4 21 7 21 H17 Q20 21 20 18 V15',
    role: GlyphRole.line,
  ),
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
    accounts => tr('Accounts', '账户'),
    downloads => tr('Downloads', '下载'),
    settings => tr('Settings', '设置'),
  };
}

// A retained widget layer alone still rasterizes its backdrop filters on each
// frame of the slide. Only capture the scene while the modal barrier covers it.
class _DrawerBackdrop extends StatefulWidget {
  const _DrawerBackdrop({required this.covered, required this.child});
  final bool covered;
  final Widget child;
  @override
  State<_DrawerBackdrop> createState() => _DrawerBackdropState();
}

class _DrawerBackdropState extends State<_DrawerBackdrop> {
  late final snapshot = SnapshotController(allowSnapshotting: widget.covered);
  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    Localizations.localeOf(context);
    Theme.brightnessOf(context);
    if (widget.covered) snapshot.clear();
  }

  @override
  void didUpdateWidget(_DrawerBackdrop oldWidget) {
    super.didUpdateWidget(oldWidget);
    snapshot.allowSnapshotting = widget.covered;
  }

  @override
  void dispose() {
    snapshot.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ExcludeFocus(
    excluding: widget.covered,
    child: TickerMode(
      enabled: !widget.covered,
      child: SnapshotWidget(
        controller: snapshot,
        autoresize: true,
        child: widget.child,
      ),
    ),
  );
}

class _ToolDrawer extends StatelessWidget {
  const _ToolDrawer({
    required this.tool,
    required this.close,
    required this.background,
    required this.child,
  });
  final _Tool? tool;
  final Widget background;
  final VoidCallback close;
  final Widget? child;

  @override
  Widget build(BuildContext context) {
    final current = tool;
    final dismiss = tr('Close', '关闭');
    return AnimatedSwitcher(
      // Keep the underlying scene still until the last outgoing panel is gone.
      layoutBuilder: (current, outgoing) {
        final covered =
            current != null ||
            outgoing.isNotEmpty ||
            ModalRoute.isCurrentOf(context) == false;
        return Stack(
          fit: StackFit.expand,
          children: [
            _DrawerBackdrop(covered: covered, child: background),
            ...outgoing,
            ?current,
          ],
        );
      },
      duration: context.disableAnimations
          ? Duration.zero
          : const Duration(milliseconds: 220),
      reverseDuration: context.disableAnimations
          ? Duration.zero
          : const Duration(milliseconds: 150),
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
            child: SlideTransition(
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
                    builder: (context) => Column(
                      children: [
                        Padding(
                          padding: const EdgeInsets.fromLTRB(20, 12, 14, 8),
                          child: Row(
                            children: [
                              Expanded(
                                child: Text(
                                  current.label,
                                  style: AppTextStyle.title2.of(
                                    context,
                                    emphasized: true,
                                  ),
                                ),
                              ),
                              _DismissButton(onPressed: close, label: dismiss),
                            ],
                          ),
                        ),
                        Expanded(
                          child: _DrawerScrollEdge(
                            key: ValueKey(current),
                            child: child!,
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

class _DrawerScrollEdge extends StatefulWidget {
  const _DrawerScrollEdge({super.key, required this.child});
  final Widget child;
  @override
  State<_DrawerScrollEdge> createState() => _DrawerScrollEdgeState();
}

class _DrawerScrollEdgeState extends State<_DrawerScrollEdge> {
  bool raised = false;
  bool update(ScrollMetrics metrics, int depth) {
    final next = metrics.extentBefore > 0;
    if (depth == 0 && metrics.axis == Axis.vertical && next != raised) {
      setState(() => raised = next);
    }
    return false;
  }

  @override
  Widget build(BuildContext context) =>
      NotificationListener<ScrollMetricsNotification>(
        onNotification: (n) => update(n.metrics, n.depth),
        child: NotificationListener<ScrollNotification>(
          onNotification: (n) => update(n.metrics, n.depth),
          child: Stack(
            fit: StackFit.expand,
            children: [
              widget.child,
              Positioned(
                top: 0,
                left: 0,
                right: 0,
                child: IgnorePointer(
                  child: AnimatedContainer(
                    duration: context.motionDuration(
                      const Duration(milliseconds: 120),
                    ),
                    height: 1 / MediaQuery.devicePixelRatioOf(context),
                    color: context.colorScheme.onSurface.withValues(
                      alpha: raised ? 0.24 : 0,
                    ),
                  ),
                ),
              ),
            ],
          ),
        ),
      );
}

// Both pages share a single position, including when a click reverses a slide.
class _WorkspaceDeck extends StatelessWidget {
  const _WorkspaceDeck({required this.current, required this.pages});
  final _Page? current;
  final List<Widget> pages;
  @override
  Widget build(BuildContext context) => TweenAnimationBuilder<double>(
    tween: Tween(end: (current?.index ?? 0).toDouble()),
    duration: current == null
        ? Duration.zero
        : context.motionDuration(const Duration(milliseconds: 235)),
    curve: Curves.easeOutCubic,
    builder: (context, position, _) => Stack(
      fit: StackFit.expand,
      children: [
        for (final (index, page) in pages.indexed)
          Visibility(
            visible: current != null && (index - position).abs() < 1,
            maintainState: true,
            child: ExcludeFocus(
              excluding: current?.index != index,
              child: IgnorePointer(
                ignoring: current?.index != index,
                child: FractionalTranslation(
                  translation: Offset(index - position, 0),
                  child: RepaintBoundary(child: page),
                ),
              ),
            ),
          ),
      ],
    ),
  );
}

class _TitleBar extends StatelessWidget {
  const _TitleBar({
    required this.tabs,
    required this.go,
    required this.showTool,
    required this.overArtwork,
    required this.covered,
  });
  final bool covered;
  final bool overArtwork;
  static final _frost = ImageFilter.blur(sigmaX: 10, sigmaY: 10);
  final ValueChanged<_Tool> showTool;
  final _SessionTabs tabs;
  final ValueChanged<_Destination> go;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final navigation = overArtwork
        ? theme.copyWith(
            colorScheme: colors.copyWith(
              primary: const Color(0xbdeceaff),
              onPrimary: const Color(0xff18172b),
              secondaryContainer: const Color(0x850e1020),
              onSurfaceVariant: const Color(0xffffffff),
            ),
          )
        : theme;
    final pages = [
      (_Page.home, tr('Home', '主页')),
      (_Page.library, tr('Library', '资源库')),
      if (tabs.page == _Page.projects) (_Page.projects, 'Gradle'),
    ];
    return SizedBox(
      height: 38,
      child: Stack(
        alignment: Alignment.center,
        children: [
          Positioned.fill(
            child: Padding(
              padding: MediaQuery.sizeOf(context).width < 720
                  ? const EdgeInsets.only(left: 100, right: 204)
                  : const EdgeInsets.symmetric(horizontal: 204),
              child: Center(
                child: FittedBox(
                  fit: BoxFit.scaleDown,
                  child: Theme(
                    data: navigation,
                    child: Stack(
                      alignment: Alignment.center,
                      children: [
                        if (overArtwork)
                          Positioned.fill(
                            child: ClipRRect(
                              borderRadius: BorderRadius.circular(19),
                              child: BackdropFilter(
                                filter: _frost,
                                child: const SizedBox.expand(),
                              ),
                            ),
                          ),
                        ConnectedButtonGroup(
                          children: [
                            for (final (page, label) in pages)
                              ConnectedButton(
                                selected: tabs.page == page,
                                first: page == pages.first.$1,
                                last: page == pages.last.$1,
                                outer: 19,
                                inner: 6,
                                background:
                                    navigation.colorScheme.secondaryContainer,
                                semanticLabel: label,
                                onTap: () => go(page),
                                builder: (color) => Container(
                                  height: 38,
                                  constraints: const BoxConstraints(
                                    minWidth: 80,
                                  ),
                                  alignment: Alignment.center,
                                  padding: const EdgeInsets.symmetric(
                                    horizontal: 19,
                                  ),
                                  child: Text(
                                    label,
                                    style: AppTextStyle.subheadline
                                        .of(context, emphasized: true)
                                        .copyWith(color: color),
                                  ),
                                ),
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
          Positioned(
            right: 14,
            child: LiquidGlassGroup(
              child: TonalButtonTheme(
                glass: true,
                size: TonalButtonSize.section,
                child: Row(
                  spacing: 8,
                  children: [
                    _LiveSessions(tabs: tabs, go: go),
                    TonalButtonGroup(
                      size: TonalButtonSize.section,
                      children: [
                        for (final tool in _Tool.values)
                          IconButton(
                            tooltip: covered ? null : tool.label,
                            icon: GlyphIcon(switch (tool) {
                              _Tool.accounts => _person,
                              _Tool.downloads => _download,
                              _Tool.settings => _settings,
                            }),
                            onPressed: () => showTool(tool),
                          ),
                      ],
                    ),
                  ],
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class _LiveSessions extends StatefulWidget {
  const _LiveSessions({required this.tabs, required this.go});
  final _SessionTabs tabs;
  final ValueChanged<_Destination> go;
  @override
  State<_LiveSessions> createState() => _LiveSessionsState();
}

class _LiveSessionsState extends State<_LiveSessions> {
  // PopupAnchor paints in a separate route. Keep it current while launches progress.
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
    final label = tr('Live status', '实时状态');
    final count = widget.tabs.sessions.length;
    final colors = context.colorScheme;
    final failed = widget.tabs.sessions.values.any((s) => s.failure != null);
    final active = widget.tabs.focused != null;
    final ink = failed
        ? colors.error
        : active
        ? colors.primary
        : colors.onSurface;
    return PopupAnchor(
      bare: true,
      placement: PopupPlacement.overAnchorEnd,
      targetBuilder: (open) => Tooltip(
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
      ),
      popupBuilder: (context) => ValueListenableBuilder(
        valueListenable: revision,
        builder: (context, _, _) {
          final sessions = widget.tabs.sessions.values;
          return PopupMenu(
            items: [
              if (sessions.isEmpty)
                PopupMenuItem(label: tr('No active sessions', '暂无活动会话')),
              for (final s in sessions)
                PopupMenuItem(
                  label: s.title,
                  subtitle: s.clientStatus,
                  checked: widget.tabs.focused == s,
                  onPressed: () {
                    if (mounted && widget.tabs.isCurrent(s)) widget.go(s);
                  },
                ),
            ],
          );
        },
      ),
    );
  }
}
