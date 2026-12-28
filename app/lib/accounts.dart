part of 'main.dart';

const _person = Glyph([
  GlyphCircle(12, 7, 4, role: GlyphRole.line),
  GlyphPath('M4 21 V19 Q4 14 12 14 Q20 14 20 19 V21 Z', role: GlyphRole.line),
]);
const _plus = Glyph([GlyphPath('M5 12 H19 M12 5 V19', role: GlyphRole.line)]);

class _AccountsPanel extends StatelessWidget {
  const _AccountsPanel({
    required this.profiles,
    required this.working,
    required this.signingIn,
    required this.login,
    required this.cancel,
    required this.offline,
    required this.choose,
    required this.guard,
  });
  final List<Profile> profiles;
  final bool working, signingIn;
  final VoidCallback login, cancel, offline;
  final void Function(Profile, bool) choose;
  final _Guard guard;

  @override
  Widget build(BuildContext context) {
    final colors = context.colorScheme;
    final enabled = !working && !signingIn;
    final height =
        MediaQuery.textScalerOf(context).scale(40).clamp(40.0, 100.0) + 38;
    return SingleChildScrollView(
      padding: const EdgeInsets.fromLTRB(16, 6, 16, 24),
      child: MotionSize(
        duration: const Duration(milliseconds: 210),
        child: Column(
          spacing: 8,
          children: [
            for (final profile in profiles)
              SizedBox(
                key: ValueKey(profile.id),
                height: height,
                child: _AccountCard(
                  profile: profile,
                  height: height,
                  enabled: enabled,
                  choose: choose,
                  guard: guard,
                ),
              ),
            SizedBox(
              height: height,
              child: PopupAnchor(
                targetBuilder: (open) => PressSurface(
                  shape: AppShape.lg,
                  fill: SurfaceLevel.card.colorOf(colors),
                  onPressed: enabled ? open : null,
                  inert: signingIn,
                  child: Padding(
                    padding: const EdgeInsets.symmetric(horizontal: 14),
                    child: Row(
                      spacing: 12,
                      children: [
                        SizedBox(
                          width: 30,
                          child: Center(
                            child: signingIn
                                ? const ActivityIndicator(size: 20)
                                : GlyphIcon(
                                    _plus,
                                    color: colors.primary,
                                    size: 26,
                                  ),
                          ),
                        ),
                        Expanded(
                          child: Text(
                            signingIn
                                ? tr('Continue in your browser', '请在浏览器中继续')
                                : tr('Add account', '添加账户'),
                            style: context.listTitleStyle,
                          ),
                        ),
                        if (signingIn)
                          _DismissButton(
                            label: tr('Cancel sign-in', '取消登录'),
                            onPressed: cancel,
                          )
                        else
                          const GlyphIcon(Glyphs.chevronDown, size: 16),
                      ],
                    ),
                  ),
                ),
                popupBuilder: (_) => PopupMenu(
                  items: [
                    PopupMenuItem(
                      label: tr('Sign in with Microsoft', '使用 Microsoft 账户登录'),
                      onPressed: login,
                    ),
                    PopupMenuItem(
                      label: tr('Add offline account', '添加离线账户'),
                      onPressed: offline,
                    ),
                  ],
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _AccountCard extends StatefulWidget {
  const _AccountCard({
    required this.profile,
    required this.height,
    required this.enabled,
    required this.choose,
    required this.guard,
  });
  final Profile profile;
  final double height;
  final bool enabled;
  final void Function(Profile, bool) choose;
  final _Guard guard;
  @override
  State<_AccountCard> createState() => _AccountCardState();
}

class _AccountCardState extends State<_AccountCard> {
  bool hover = false, focused = false;
  @override
  Widget build(BuildContext context) {
    final p = widget.profile;
    final colors = context.colorScheme;
    final remove =
        widget.enabled &&
        (hover || focused || MediaQuery.accessibleNavigationOf(context));
    return MouseRegion(
      onEnter: (_) => setState(() => hover = true),
      onExit: (_) => setState(() => hover = false),
      child: Focus(
        canRequestFocus: false,
        onFocusChange: (v) => setState(() => focused = v),
        child: Stack(
          fit: StackFit.expand,
          children: [
            SelectionSurface(
              height: widget.height,
              corner: AppCorner.lg,
              fill: p.selected
                  ? colors.primaryContainer
                  : SurfaceLevel.card.colorOf(colors),
              selected: p.selected,
              onPressed: widget.enabled
                  ? () {
                      if (!p.selected) widget.choose(p, false);
                    }
                  : null,
              padding: const EdgeInsets.only(left: 14, right: 50),
              child: Row(
                spacing: 12,
                children: [
                  SizedBox(
                    width: 30,
                    child: AnimatedOpacity(
                      duration: context.motionDuration(
                        const Duration(milliseconds: 150),
                      ),
                      opacity: p.selected ? 1 : 0,
                      child: GlyphIcon(
                        Glyphs.check,
                        size: 28,
                        color: colors.onPrimaryContainer,
                      ),
                    ),
                  ),
                  const SizedBox(width: 44),
                  Expanded(
                    child: Column(
                      mainAxisAlignment: MainAxisAlignment.center,
                      crossAxisAlignment: CrossAxisAlignment.start,
                      spacing: 3,
                      children: [
                        Text(
                          p.name,
                          style: context.listTitleStyle.copyWith(
                            color: p.selected
                                ? colors.onPrimaryContainer
                                : colors.onSurface,
                          ),
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                        ),
                        Text(
                          p.local ? tr('Offline', '离线账户') : 'Microsoft',
                          style: context.listSubtitleStyle.copyWith(
                            color: p.selected
                                ? colors.onPrimaryContainer.withValues(
                                    alpha: .8,
                                  )
                                : colors.onSurfaceVariant,
                          ),
                        ),
                      ],
                    ),
                  ),
                ],
              ),
            ),
            Positioned(
              left: 56,
              top: 0,
              bottom: 0,
              child: Center(
                child: _PlayerHead(
                  profile: p,
                  guard: widget.guard,
                  enabled: widget.enabled,
                ),
              ),
            ),
            Positioned(
              right: 10,
              top: 0,
              bottom: 0,
              child: Center(
                child: ExcludeFocus(
                  excluding: !remove,
                  child: IgnorePointer(
                    ignoring: !remove,
                    child: AnimatedOpacity(
                      duration: context.motionDuration(
                        const Duration(milliseconds: 100),
                      ),
                      opacity: remove ? 1 : 0,
                      child: _DismissButton(
                        label: p.local
                            ? tr('Remove account', '移除账户')
                            : tr('Sign out', '退出登录'),
                        onPressed: () => widget.choose(p, true),
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _PlayerHead extends StatefulWidget {
  const _PlayerHead({
    required this.profile,
    required this.enabled,
    required this.guard,
  });
  final Profile profile;
  final bool enabled;
  final _Guard guard;
  @override
  State<_PlayerHead> createState() => _PlayerHeadState();
}

class _PlayerHeadState extends State<_PlayerHead> {
  OfflineSkin? local;
  ImageProvider? skin;

  @override
  void initState() {
    super.initState();
    load();
  }

  Future<void> load() async {
    final profile = widget.profile;
    if (profile.local) {
      try {
        final current = await offlineSkin(preview: _preview, id: profile.id);
        if (mounted) apply(current);
      } on AnyhowException catch (error) {
        if (mounted) await widget.guard(() => Future.error(error));
      }
      return;
    }
    String? path;
    try {
      path = await accountSkin(preview: _preview, id: profile.id);
    } on AnyhowException {
      // An online profile can still use its default skin without a network.
    }
    if (mounted) {
      setState(
        () => skin = path == null
            ? _javaDefault(profile.id)
            : FileImage(File(path)),
      );
    }
  }

  void apply(OfflineSkin current) => setState(() {
    local = current;
    skin = _skinProvider(current);
  });

  Future<void> pick() async {
    final selected = await showFloatingDialog<OfflineSkin>(
      context: context,
      dismissible: false,
      child: _SkinPicker(id: widget.profile.id, initial: local!),
    );
    if (mounted && selected != null) apply(selected);
  }

  @override
  Widget build(BuildContext context) {
    final source = skin;
    if (source == null) return const SizedBox.square(dimension: 44);
    final child = _SkinFace(source, key: ObjectKey(source), size: 44);
    if (!widget.profile.local) return IgnorePointer(child: child);
    final label = tr('Change skin', '更换皮肤');
    return Tooltip(
      message: label,
      child: Semantics(
        label: label,
        child: PressSurface(
          fill: context.colorScheme.secondaryContainer,
          shape: AppShape.all(8),
          onPressed: widget.enabled ? pick : null,
          child: child,
        ),
      ),
    );
  }
}

class _HeadPainter extends CustomPainter {
  const _HeadPainter(this.skin);
  final ui.Image skin;
  @override
  void paint(Canvas canvas, Size size) {
    final paint = Paint()..filterQuality = FilterQuality.none;
    // Vanilla face and transparent hat overlay use the same UVs on both layouts.
    final unit = skin.width / 8;
    for (final column in [1, 5]) {
      canvas.drawImageRect(
        skin,
        Rect.fromLTWH(column * unit, unit, unit, unit),
        Offset.zero & size,
        paint,
      );
    }
  }

  @override
  bool shouldRepaint(_HeadPainter old) => old.skin != skin;
}
