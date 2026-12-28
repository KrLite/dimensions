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
  downloads,
  settings;

  String get label => switch (this) {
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
                          padding: const EdgeInsets.fromLTRB(24, 12, 16, 4),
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
                              IconButton(
                                onPressed: close,
                                tooltip: dismiss,
                                icon: const GlyphIcon(Glyphs.close),
                              ),
                            ],
                          ),
                        ),
                        Expanded(
                          child: KeyedSubtree(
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

class _WorkspacePage extends StatelessWidget {
  const _WorkspacePage({required this.active, required this.child});
  final bool active;
  final Widget child;

  @override
  Widget build(BuildContext context) => TweenAnimationBuilder<double>(
    // Translate the retained layer instead of fading an offscreen full-window copy.
    tween: Tween(end: active ? 1 : 0),
    duration: active
        ? context.motionDuration(const Duration(milliseconds: 140))
        : Duration.zero,
    curve: Curves.easeOutCubic,
    builder: (context, amount, child) => Visibility(
      visible: active,
      maintainState: true,
      child: Transform.translate(
        offset: Offset(0, 5 * (1 - amount)),
        child: child,
      ),
    ),
    child: RepaintBoundary(child: child),
  );
}

class _TitleBar extends StatelessWidget {
  const _TitleBar({
    required this.tabs,
    required this.go,
    required this.showTool,
    required this.overArtwork,
  });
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
      (_Page.library, tr('Library', '实例库')),
      if (tabs.page == _Page.projects) (_Page.projects, 'Gradle'),
    ];
    return SizedBox(
      height: 38,
      child: Stack(
        alignment: Alignment.center,
        children: [
          Positioned.fill(
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 166),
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
                            tooltip: tool.label,
                            icon: GlyphIcon(
                              tool == _Tool.downloads ? _download : _settings,
                            ),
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
