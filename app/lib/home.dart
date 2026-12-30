import 'dart:io';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart' show kDebugMode;
import 'package:flutter/widgets.dart';
import 'package:prism_ui/icons/icons.dart';
import 'package:prism_ui/prism_ui.dart';

import 'cover_tint.dart';
import 'instance.dart';
import 'motion.dart';
import 'panorama.dart';
import 'src/rust/api.dart';
import 'strings.dart';

const _preview = kDebugMode && bool.fromEnvironment('DIMENSIONS_PREVIEW');
const _white = Color(0xffffffff);
const _shadow = [
  Shadow(color: Color(0x80050a20), blurRadius: 8, offset: Offset(0, 2)),
];
const _play = Glyph([
  GlyphPath(
    'M5 4 C5 2.5 6.6 1.8 8 2.6 L21 10.4 C22.3 11.2 22.3 12.8 21 13.6 L8 21.4 C6.6 22.2 5 21.5 5 20 Z',
    solid: true,
  ),
]);
const _edit = Glyph([
  GlyphPath(
    'M3 21 L4.3 15.8 L16.5 3.6 C18.8 1.3 22.7 5.2 20.4 7.5 L8.2 19.7 Z M14.5 5.6 L18.4 9.5',
    role: GlyphRole.line,
  ),
]);

class InstanceArt extends StatelessWidget {
  const InstanceArt({super.key, required this.row});
  final Instance row;
  @override
  Widget build(BuildContext context) => _thumbnail(row, row.coverPath);
}

class Home extends StatefulWidget {
  const Home({
    super.key,
    required this.current,
    required this.recent,
    required this.onPlay,
    required this.onEdit,
    required this.onSelect,
    required this.playLabel,
    required this.coverPath,
  });

  final Instance current;
  final List<Instance> recent;
  final VoidCallback? onPlay;
  final VoidCallback onEdit;
  final ValueChanged<Instance> onSelect;
  final String playLabel;
  final String? coverPath;
  @override
  State<Home> createState() => _HomeState();
}

class _HomeState extends State<Home> {
  Instance? preview;
  Instance get current => preview ?? widget.current;
  List<Instance> get recent => widget.recent;
  String? get coverPath =>
      preview == null ? widget.coverPath : preview!.coverPath;
  VoidCallback? get onPlay => preview == null ? widget.onPlay : null;
  VoidCallback get onEdit => widget.onEdit;
  String get playLabel => widget.playLabel;
  @override
  void didUpdateWidget(Home oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.current.id != widget.current.id ||
        !recent.contains(preview)) {
      preview = null;
    }
  }

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) {
      final size = constraints.biggest;
      final stacked = size.width < 660;
      final solo = recent.isEmpty;
      final bottom =
          size.height *
          (solo
              ? .14
              : stacked
              ? .05
              : .08);
      final hero = _hero(center: solo || stacked, size: size);
      final deck = solo
          ? null
          : _Deck(
              current: widget.current,
              recent: recent,
              onSelect: widget.onSelect,
              onPreview: (row) {
                final next = row?.id == widget.current.id ? null : row;
                if (preview != next) setState(() => preview = next);
              },
              coverPath: widget.coverPath,
              width: size.width * (stacked ? .88 : .49),
              height: ui.clampDouble(
                size.height * (stacked ? .23 : .29),
                120,
                240,
              ),
            );
      return Stack(
        fit: StackFit.expand,
        children: [
          _background(context, raised: (stacked && !solo) || size.height < 530),
          Padding(
            padding: EdgeInsets.only(
              top: 64,
              left: size.width * .05,
              right: size.width * .05,
            ),
            child: SingleChildScrollView(
              padding: EdgeInsets.only(bottom: bottom),
              child: ConstrainedBox(
                constraints: BoxConstraints(
                  minHeight: math.max(0, size.height - 64 - bottom),
                ),
                child: Align(
                  alignment: Alignment.bottomCenter,
                  child: deck == null
                      ? hero
                      : stacked
                      ? Column(
                          mainAxisSize: MainAxisSize.min,
                          spacing: 24,
                          children: [hero, deck],
                        )
                      : Row(
                          crossAxisAlignment: CrossAxisAlignment.end,
                          spacing: 24,
                          children: [
                            Expanded(child: hero),
                            deck,
                          ],
                        ),
                ),
              ),
            ),
          ),
        ],
      );
    },
  );

  Widget _background(BuildContext context, {required bool raised}) {
    final path = coverPath;
    if (path == null) {
      return Panorama(
        version: current.version,
        preview: _preview,
        transient: preview != null,
        raised: raised,
        fallback: const _NeutralCover(),
      );
    }
    final image = FileImage(File(path));
    // Fade the tint with its cover, never over the next instance's artwork.
    final scene = CoverTint(
      key: ValueKey(current.id),
      palette: coverPalette(image),
      raised: raised,
      child: _Cover(image: image),
    );
    final duration = Motion.fadesOnly(context)
        ? const Duration(milliseconds: 100)
        : context.motionDuration(const Duration(milliseconds: 180));
    if (duration == Duration.zero) return scene;
    return PageTransitionSwitcher(
      key: ValueKey(duration),
      duration: duration,
      layoutBuilder: (entries) =>
          Stack(fit: StackFit.expand, children: entries),
      transitionBuilder: (child, animation, _) =>
          FadeTransition(opacity: animation, child: child),
      child: scene,
    );
  }

  Widget _hero({required bool center, required Size size}) {
    final compact = size.width < 760 || size.height < 530;
    final height = compact ? 54.0 : 64.0;
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: center
          ? CrossAxisAlignment.center
          : CrossAxisAlignment.start,
      children: [
        Semantics(
          header: true,
          child: Tooltip(
            message: current.name,
            excludeFromSemantics: true,
            child: Text(
              current.name,
              textAlign: center ? TextAlign.center : TextAlign.start,
              maxLines: 2,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                fontSize: ui.clampDouble(size.width * .044, 32, 52),
                fontWeight: FontWeight.w700,
                letterSpacing: -1.1,
                height: 1.08,
                color: _white,
                shadows: _shadow,
              ),
            ),
          ),
        ),
        const SizedBox(height: 7),
        Text(
          current.loader == 'Vanilla'
              ? 'Minecraft ${current.version}'
              : 'Minecraft ${current.version} (${current.loaderLabel})',
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
          style: const TextStyle(
            fontSize: 16,
            fontWeight: FontWeight.w500,
            color: Color(0xe6ffffff),
            shadows: _shadow,
          ),
        ),
        SizedBox(height: compact ? 16 : 22),
        Row(
          mainAxisSize: MainAxisSize.min,
          spacing: 12,
          children: [
            Flexible(
              child: FilledButton.icon(
                key: ValueKey(onPlay != null),
                onPressed: onPlay,
                style: ButtonStyle.from(
                  foregroundColor: const Color(0xff12132a),
                  backgroundColor: _white,
                  disabledForegroundColor: const Color(0xcfffffff),
                  disabledBackgroundColor: const Color(0x523e4059),
                  minimumSize: Size(compact ? 156 : 182, height),
                  fixedSize: Size.fromHeight(height),
                  padding: EdgeInsets.symmetric(horizontal: compact ? 18 : 28),
                  textStyle: Theme.of(context).displayTextStyle.copyWith(
                    fontSize: compact ? 18 : 20,
                    fontWeight: FontWeight.w700,
                  ),
                ),
                icon: const GlyphIcon(_play, size: 21),
                label: Semantics(
                  label: playLabel,
                  excludeSemantics: true,
                  child: Text(
                    playLabel,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                  ),
                ),
              ),
            ),
            IconButton(
              tooltip: t.home.editInstance,
              onPressed: onEdit,
              style: ButtonStyle(
                fixedSize: Size.square(height),
                foregroundColor: const WidgetStatePropertyAll(_white),
                backgroundColor: const WidgetStatePropertyAll(
                  Color(0x28ffffff),
                ),
                side: const WidgetStatePropertyAll(
                  BorderSide(color: Color(0x47ffffff)),
                ),
              ),
              icon: const GlyphIcon(_edit, size: 23),
            ),
          ],
        ),
      ],
    );
  }
}

class _Deck extends StatefulWidget {
  const _Deck({
    required this.current,
    required this.recent,
    required this.onSelect,
    required this.onPreview,
    required this.coverPath,
    required this.width,
    required this.height,
  });

  final Instance current;
  final List<Instance> recent;
  final ValueChanged<Instance> onSelect;
  final ValueChanged<Instance?> onPreview;
  final String? coverPath;
  final double width;
  final double height;

  @override
  State<_Deck> createState() => _DeckState();
}

class _DeckState extends State<_Deck> {
  int _first = 0;
  String? _hovered;
  String? _focused;
  Instance? _dragged;
  double? _position;
  late Duration _motion;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _motion = Motion.fadesOnly(context)
        ? Duration.zero
        : context.motionDuration(const Duration(milliseconds: 140));
    if (_motion == Duration.zero) _position = null;
  }

  void _hover(Instance item, bool entered) {
    if (!entered && _hovered != item.id) return;
    setState(() => _hovered = entered ? item.id : null);
    if (_dragged == null) widget.onPreview(entered ? item : null);
  }

  void _scrub(double x, double width) {
    final position = ((x / width - .5) / .82).clamp(0.0, _count - 1.0);
    final slot = position.round();
    if (_motion != Duration.zero && _position != position) {
      setState(() => _position = position);
    }
    final item = widget.recent[_first + slot];
    if (_dragged == item) return;
    _dragged = item;
    widget.onPreview(item);
  }

  void _end(bool commit) {
    final item = _dragged;
    if (item == null) return;
    setState(() {
      _position = null;
      _dragged = null;
    });
    widget.onPreview(null);
    if (commit && widget.recent.contains(item)) {
      widget.onSelect(item);
    }
  }

  static int _capacity(double width) =>
      math.min(4, math.max(1, (width - 18) ~/ 84));

  int get _count => math.min(widget.recent.length, _capacity(widget.width));

  // Preserve the visible cards when possible, including a partial last page.
  static int _start(int first, int count, int length, int selected) {
    final end = length - count;
    if (selected < 0) return math.min(first, end);
    return math.min(
      end,
      math.max(selected - count + 1, math.min(first, selected)),
    );
  }

  @override
  void initState() {
    super.initState();
    _revealCurrent();
  }

  @override
  void didUpdateWidget(_Deck oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (_dragged == null &&
            (oldWidget.current.id != widget.current.id ||
                _capacity(oldWidget.width) != _capacity(widget.width) ||
                oldWidget.recent.length != widget.recent.length ||
                oldWidget.recent.indexOf(oldWidget.current) !=
                    widget.recent.indexOf(widget.current)) ||
        _first + _count > widget.recent.length) {
      _revealCurrent();
    }
  }

  void _revealCurrent() {
    final index = widget.recent.indexWhere(
      (item) => item.id == widget.current.id,
    );
    _first = _start(_first, _count, widget.recent.length, index);
  }

  @override
  Widget build(BuildContext context) {
    final count = _count;
    final last = widget.recent.length - count;
    final spans = 1 + (count - 1) * .82;
    final width = math.min(widget.width / spans, widget.height * .86);
    final height = math.min(widget.height, width * 1.32);
    final front = _dragged?.id ?? _hovered ?? _focused ?? widget.current.id;
    final duration = _position == null ? _motion : Duration.zero;
    assert(_first >= 0 && _first + count <= widget.recent.length);
    assert(width * spans <= widget.width + .001);

    Widget card(int slot) {
      final item = widget.recent[_first + slot];
      // Hover changes the preview, not the hit target under the pointer.
      final selected = item.id == (_dragged ?? widget.current).id;
      final lift = _position == null
          ? (selected ? 1.0 : 0.0)
          : math.max(0.0, 1 - (_position! - slot).abs());
      final tilt = count == 1 ? 0.0 : const [-6.0, 2.5, -3.5, 5.5][slot];
      return Positioned(
        key: ValueKey(item.id),
        left: slot * width * .82,
        bottom: 0,
        width: width,
        height: height,
        child: AnimatedSlide(
          key: ValueKey(_motion),
          offset: Offset(0, -.075 * lift),
          duration: duration,
          curve: Curves.easeOut,
          child: AnimatedRotation(
            turns: (1 - lift) * tilt / 360,
            duration: duration,
            curve: Curves.easeOut,
            child: _face(item, width, height, selected, item.id == front),
          ),
        ),
      );
    }

    return SizedBox(
      width: math.min(widget.width, math.max(174, width * spans)),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          Row(
            children: [
              Expanded(
                child: Text(
                  t.home.recentlyPlayed,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: const TextStyle(
                    fontSize: 18,
                    fontWeight: FontWeight.w600,
                    color: _white,
                    shadows: _shadow,
                  ),
                ),
              ),
              if (last > 0) ...[
                _pageButton(
                  t.home.previousInstances,
                  Glyphs.chevronBack,
                  math.max(0, _first - count),
                ),
                _pageButton(
                  t.home.nextInstances,
                  Glyphs.chevronForward,
                  math.min(last, _first + count),
                ),
              ],
            ],
          ),
          SizedBox(
            width: width * spans,
            height: height * 1.08 + 12,
            child: GestureDetector(
              behavior: HitTestBehavior.opaque,
              onHorizontalDragStart: count < 2
                  ? null
                  : (d) => _scrub(d.localPosition.dx, width),
              onHorizontalDragUpdate: count < 2
                  ? null
                  : (d) => _scrub(d.localPosition.dx, width),
              onHorizontalDragEnd: (_) => _end(true),
              onHorizontalDragCancel: () => _end(false),
              // An accepted horizontal drag also receives onEnd on pointer cancel.
              child: Listener(
                onPointerCancel: (_) => _end(false),
                child: Stack(
                  clipBehavior: Clip.none,
                  children: [
                    for (var i = 0; i < count; i++)
                      if (widget.recent[_first + i].id != front) card(i),
                    for (var i = 0; i < count; i++)
                      if (widget.recent[_first + i].id == front) card(i),
                  ],
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }

  Widget _face(
    Instance item,
    double width,
    double height,
    bool selected,
    bool front,
  ) {
    final radius = BorderRadius.circular(math.min(19.0, width * .13));
    final label = Align(
      alignment: Alignment.bottomCenter,
      child: Padding(
        padding: EdgeInsets.only(
          left: width * .16,
          right: width * .16,
          bottom: height * .08,
        ),
        child: Text(
          item.name,
          textAlign: TextAlign.center,
          maxLines: 2,
          overflow: TextOverflow.ellipsis,
          style: TextStyle(
            fontSize: width < 125 ? 13 : 15,
            fontWeight: FontWeight.w600,
            height: 1.15,
            color: _white,
            shadows: _shadow,
          ),
        ),
      ),
    );
    final control = Semantics(
      button: true,
      selected: selected,
      child: PressRegion(
        onTap: () => widget.onSelect(item),
        onHover: (value) => _hover(item, value),
        onFocusChange: (value) =>
            setState(() => _focused = value ? item.id : null),
        overlay: PressRegion.pressOverlay,
        shape: RoundedRectangleBorder(borderRadius: radius),
        child: DecoratedBox(
          decoration: BoxDecoration(
            borderRadius: radius,
            border: Border.all(
              color: front || selected ? _white : const Color(0x4dffffff),
              width: front || selected ? 2 : 1,
            ),
            gradient: const LinearGradient(
              begin: Alignment(0, -.25),
              end: Alignment.bottomCenter,
              colors: [Color(0x00040918), Color(0xed040918)],
            ),
          ),
          child: label,
        ),
      ),
    );
    return DecoratedBox(
      decoration: BoxDecoration(
        borderRadius: radius,
        boxShadow: const [
          BoxShadow(
            color: Color(0x7006091c),
            blurRadius: 12,
            offset: Offset(0, 5),
          ),
        ],
      ),
      child: ClipRRect(
        borderRadius: radius,
        child: Stack(
          fit: StackFit.expand,
          children: [
            _thumbnail(
              item,
              item.id == widget.current.id ? widget.coverPath : item.coverPath,
            ),
            control,
          ],
        ),
      ),
    );
  }

  Widget _pageButton(String label, Glyph glyph, int start) => IconButton(
    tooltip: label,
    onPressed: start == _first
        ? null
        : () {
            setState(() {
              _first = start;
              _hovered = null;
            });
            widget.onPreview(null);
          },
    style: ButtonStyle.from(
      foregroundColor: _white,
      disabledForegroundColor: const Color(0x66ffffff),
    ),
    icon: GlyphIcon(glyph, size: 18),
  );
}

Widget _thumbnail(Instance row, String? path) {
  if (path != null) {
    // Replacing a cover evicts its stream but keeps the path.
    return _Cover(key: ObjectKey(row), image: FileImage(File(path)));
  }
  return ValueListenableBuilder(
    valueListenable: Panorama.thumbnail(row.version, preview: _preview),
    builder: (context, image, _) => _Cover(image: image),
  );
}

class _Cover extends StatelessWidget {
  const _Cover({super.key, required this.image});

  final FileImage? image;

  @override
  Widget build(BuildContext context) {
    final provider = image;
    const fallback = _NeutralCover();
    return RepaintBoundary(
      child: provider == null
          ? fallback
          : Image(
              image: provider,
              fit: BoxFit.cover,
              excludeFromSemantics: true,
              frameBuilder: (context, child, frame, synchronous) =>
                  frame == null ? fallback : child,
              errorBuilder: (context, error, stack) => fallback,
            ),
    );
  }
}

class _NeutralCover extends StatelessWidget {
  const _NeutralCover();

  @override
  Widget build(BuildContext context) {
    final colors = context.colorScheme;
    return DecoratedBox(
      decoration: BoxDecoration(
        gradient: LinearGradient(
          begin: Alignment.topLeft,
          end: Alignment.bottomRight,
          colors: [
            Color.lerp(
              colors.surfaceContainerHigh,
              colors.onSurfaceVariant,
              .25,
            )!,
            colors.surface,
          ],
        ),
      ),
    );
  }
}
