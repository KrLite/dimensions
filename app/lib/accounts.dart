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
      child: _AccountMotion(
        profiles: profiles,
        height: height,
        row: (profile) => _AccountCard(
          key: ValueKey(profile.id),
          profile: profile,
          height: height,
          enabled: enabled,
          choose: choose,
          guard: guard,
        ),
        footer: PopupAnchor(
          targetBuilder: (open) => ChoiceSurface(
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
                          : GlyphIcon(_plus, color: colors.primary, size: 26),
                    ),
                  ),
                  Expanded(
                    child: Text(
                      signingIn
                          ? t.accounts.continueInYourBrowser
                          : t.accounts.addAccount,
                      style: context.listTitleStyle,
                    ),
                  ),
                  if (signingIn)
                    _DismissButton(
                      label: t.accounts.cancelSignIn,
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
                label: t.accounts.signInWithMicrosoft,
                onPressed: login,
              ),
              PopupMenuItem(
                label: t.common.addOfflineAccount,
                onPressed: offline,
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _AccountRowKey extends ValueKey<String> {
  const _AccountRowKey(super.value);
}

const _accountFooterKey = ValueKey('account footer');
const _accountShown = AlwaysStoppedAnimation(1.0);

typedef _AccountFrame = ({Profile profile, double y, double shown});
typedef _AccountFlight = ({
  Profile profile,
  int? index,
  Animation<double> y,
  Animation<double> shown,
});

class _AccountMotion extends StatefulWidget {
  const _AccountMotion({
    required this.profiles,
    required this.height,
    required this.row,
    required this.footer,
  });

  final List<Profile> profiles;
  final double height;
  final Widget Function(Profile) row;
  final Widget footer;

  @override
  State<_AccountMotion> createState() => _AccountMotionState();
}

class _AccountMotionState extends State<_AccountMotion>
    with SingleTickerProviderStateMixin {
  final _flights = <String, _AccountFlight>{};
  late final AnimationController _change = _controller();
  Animation<double> _footerY = const AlwaysStoppedAnimation(0);
  Animation<double> _listHeight = const AlwaysStoppedAnimation(0);
  bool _fadeOnly = false;

  double get _extent => widget.height + 8;
  double _targetHeight(int count) => count * _extent + widget.height;

  AnimationController _controller() =>
      AnimationController(vsync: this)..addStatusListener((status) {
        if (status == AnimationStatus.completed) _finish();
      });

  void _clear() {
    _change.stop();
    _flights.clear();
    _footerY = AlwaysStoppedAnimation(widget.profiles.length * _extent);
    _listHeight = AlwaysStoppedAnimation(_targetHeight(widget.profiles.length));
  }

  void _finish() {
    if (_flights.isNotEmpty) setState(_clear);
  }

  @override
  void dispose() {
    _change.dispose();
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
  void didUpdateWidget(_AccountMotion oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.height != widget.height) {
      _clear();
      return;
    }
    final old = oldWidget.profiles;
    final profiles = widget.profiles;
    if (old.length == profiles.length) {
      var same = true;
      for (var i = 0; i < profiles.length; i++) {
        if (old[i].id != profiles[i].id) {
          same = false;
          break;
        }
      }
      if (same) return;
    }
    if (!_fadeOnly && context.disableAnimations) {
      _clear();
      return;
    }
    _transition(oldWidget);
  }

  Animation<double> _tween(
    double begin,
    double end,
    Animation<double> parent,
  ) => begin == end
      ? AlwaysStoppedAnimation(end)
      : Tween<double>(begin: begin, end: end).animate(parent);

  void _transition(_AccountMotion oldWidget) {
    final starts = <String, _AccountFrame>{};
    late double footerStart, heightStart;
    if (_flights.isEmpty) {
      for (var i = 0; i < oldWidget.profiles.length; i++) {
        final profile = oldWidget.profiles[i];
        starts[profile.id] = (profile: profile, y: i * _extent, shown: 1);
      }
      footerStart = oldWidget.profiles.length * _extent;
      heightStart = _targetHeight(oldWidget.profiles.length);
    } else {
      for (final entry in _flights.entries) {
        final flight = entry.value;
        starts[entry.key] = (
          profile: flight.index == null
              ? flight.profile
              : oldWidget.profiles[flight.index!],
          y: flight.y.value,
          shown: flight.shown.value,
        );
      }
      footerStart = _footerY.value;
      heightStart = _listHeight.value;
      _change.stop();
      _flights.clear();
    }

    final change = _change;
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
    for (var i = 0; i < widget.profiles.length; i++) {
      final profile = widget.profiles[i];
      final target = i * _extent;
      final start = starts.remove(profile.id);
      final y = _fadeOnly
          ? AlwaysStoppedAnimation(target)
          : _tween(start?.y ?? target, target, move);
      final shown = _tween(start?.shown ?? 0, 1, move);
      if (y.value != target || shown.value != 1) changed = true;
      _flights[profile.id] = (profile: profile, index: i, y: y, shown: shown);
    }
    for (final entry in starts.entries) {
      if (entry.value.shown == 0) continue;
      changed = true;
      _flights[entry.key] = (
        profile: entry.value.profile,
        index: null,
        y: AlwaysStoppedAnimation(entry.value.y),
        shown: _tween(entry.value.shown, 0, exit),
      );
    }

    final footerTarget = widget.profiles.length * _extent;
    final heightTarget = _targetHeight(widget.profiles.length);
    _footerY = _fadeOnly
        ? AlwaysStoppedAnimation(footerTarget)
        : _tween(footerStart, footerTarget, move);
    _listHeight = _fadeOnly
        ? AlwaysStoppedAnimation(heightTarget)
        : _tween(heightStart, heightTarget, move);
    if (footerStart != footerTarget || heightStart != heightTarget) {
      changed = true;
    }
    if (!changed) {
      _clear();
      return;
    }
    change.duration = Duration(milliseconds: _fadeOnly ? 110 : 260);
    change.forward(from: 0);
  }

  Widget _row(Profile profile, _AccountFlight? flight) {
    final exiting = flight != null && flight.index == null;
    final shown = flight?.shown ?? _accountShown;
    return IgnorePointer(
      ignoring: exiting,
      child: ExcludeFocus(
        excluding: exiting,
        child: ExcludeSemantics(
          excluding: exiting,
          child: FadeTransition(
            opacity: shown,
            child: _AccountScale(amount: shown, child: widget.row(profile)),
          ),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final moving = _flights.isNotEmpty;
    final profiles = widget.profiles;
    Widget contents() => SizedBox(
      height: moving ? _listHeight.value : _targetHeight(profiles.length),
      child: Stack(
        clipBehavior: Clip.none,
        children: [
          for (var i = 0; i < profiles.length; i++)
            Positioned(
              key: _AccountRowKey(profiles[i].id),
              top: moving ? _flights[profiles[i].id]!.y.value : i * _extent,
              left: 0,
              right: 0,
              height: widget.height,
              child: _row(
                profiles[i],
                moving ? _flights[profiles[i].id] : null,
              ),
            ),
          if (moving)
            for (final entry in _flights.entries)
              if (entry.value.index == null)
                Positioned(
                  key: _AccountRowKey(entry.key),
                  top: entry.value.y.value,
                  left: 0,
                  right: 0,
                  height: widget.height,
                  child: _row(entry.value.profile, entry.value),
                ),
          Positioned(
            key: _accountFooterKey,
            top: moving ? _footerY.value : profiles.length * _extent,
            left: 0,
            right: 0,
            height: widget.height,
            child: widget.footer,
          ),
        ],
      ),
    );
    return AnimatedBuilder(animation: _change, builder: (_, _) => contents());
  }
}

class _AccountScale extends AnimatedWidget {
  const _AccountScale({required this.amount, required this.child})
    : super(listenable: amount);

  final Animation<double> amount;
  final Widget child;

  @override
  Widget build(BuildContext context) => Transform.scale(
    scaleX: 1,
    scaleY: .92 + .08 * amount.value,
    child: child,
  );
}

class _AccountCard extends StatefulWidget {
  const _AccountCard({
    super.key,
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
                          p.local ? t.accounts.offlineAccount : 'Microsoft',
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
                            ? t.accounts.removeAccount
                            : t.accounts.signOut,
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

class _SkinChanged extends Notification {
  const _SkinChanged(this.id);
  final String id;
}

class _PlayerHead extends StatefulWidget {
  const _PlayerHead({
    required this.profile,
    required this.enabled,
    required _Guard this.guard,
  });
  const _PlayerHead.toolbar(this.profile, {required super.key})
    : enabled = false,
      guard = null;
  final Profile profile;
  final bool enabled;
  final _Guard? guard;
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
      } catch (error) {
        if (!_isBridgeError(error)) rethrow;
        if (mounted) await widget.guard?.call(() => Future.error(error));
      }
      return;
    }
    String? path;
    try {
      path = await accountSkin(preview: _preview, id: profile.id);
    } catch (error) {
      if (!_isBridgeError(error)) rethrow;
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
    if (mounted && selected != null) {
      apply(selected);
      _SkinChanged(widget.profile.id).dispatch(context);
    }
  }

  @override
  Widget build(BuildContext context) {
    final source = skin;
    if (widget.guard == null) {
      return source == null
          ? const GlyphIcon(_person)
          : ClipOval(
              child: _SkinFace(source, key: ObjectKey(source), size: 24),
            );
    }
    if (source == null) return const SizedBox.square(dimension: 44);
    final child = _SkinFace(source, key: ObjectKey(source), size: 44);
    if (!widget.profile.local) return IgnorePointer(child: child);
    final label = t.accounts.changeSkin;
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
