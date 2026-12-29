part of 'main.dart';

ThemeData _theme(Brightness brightness) => ThemeData(
  colorScheme: seededColorScheme(
    seedColor: const Color(0xff7c3cf4),
    brightness: brightness,
  ),
);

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
                            fade: current != _Tool.accounts,
                            child: LiquidGlassScope(
                              enabled: current == _Tool.settings,
                              quality: LiquidGlassQuality.standard,
                              child: LiquidGlassHost(
                                enabled: current == _Tool.settings,
                                child: child!,
                              ),
                            ),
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
  const _DrawerScrollEdge({super.key, required this.fade, required this.child});
  final bool fade;
  final Widget child;
  @override
  State<_DrawerScrollEdge> createState() => _DrawerScrollEdgeState();
}

class _DrawerScrollEdgeState extends State<_DrawerScrollEdge> {
  static const fadeHeight = 24.0;
  double extent = 0;
  bool update(ScrollMetrics metrics, int depth) {
    if (depth != 0 || metrics.axis != Axis.vertical) return false;
    final next = metrics.extentBefore.clamp(
      0.0,
      widget.fade ? fadeHeight : 1.0,
    );
    if (next != extent) setState(() => extent = next);
    return false;
  }

  @override
  Widget build(BuildContext context) =>
      NotificationListener<ScrollMetricsNotification>(
        onNotification: (n) => update(n.metrics, n.depth),
        child: NotificationListener<ScrollNotification>(
          onNotification: (n) => update(n.metrics, n.depth),
          child: widget.fade
              ? ShaderMask(
                  blendMode: BlendMode.dstIn,
                  shaderCallback: (bounds) => LinearGradient(
                    begin: Alignment.topCenter,
                    end: Alignment.bottomCenter,
                    colors: [
                      const Color(0xff000000)
                          .withValues(alpha: 1 - extent / fadeHeight),
                      const Color(0xff000000),
                    ],
                  ).createShader(Rect.fromLTWH(0, 0, bounds.width, fadeHeight)),
                  child: widget.child,
                )
              : Stack(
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
                            alpha: extent > 0 ? 0.24 : 0,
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
  final LauncherPage? current;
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
    required this.downloadTarget,
    required this.transfers,
    required this.tabs,
    required this.go,
    required this.showTool,
    required this.overArtwork,
  });
  final GlobalKey downloadTarget;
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
              primary: const Color(0xbdeceaff),
              onPrimary: const Color(0xff18172b),
              secondaryContainer: const Color(0x850e1020),
              onSurfaceVariant: const Color(0xffffffff),
            ),
          )
        : theme;
    final pages = [
      (LauncherPage.home, t.navigation.home),
      (LauncherPage.library, t.navigation.instanceLibrary),
      if (tabs.page == LauncherPage.projects) (LauncherPage.projects, 'Gradle'),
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
                                padding: const EdgeInsets.symmetric(
                                  horizontal: 19,
                                ),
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
                                  color:
                                      navigation.colorScheme.secondaryContainer,
                                  child: content,
                                ),
                              );
                            },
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
                                : GlyphIcon(
                                    tool == _Tool.accounts
                                        ? _person
                                        : _settings,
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
              subtitle: s.clientStatus,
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
