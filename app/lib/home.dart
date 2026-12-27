import 'dart:io';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart' show kDebugMode;
import 'package:flutter/widgets.dart';
import 'package:prism_ui/icons/icons.dart';
import 'package:prism_ui/prism_ui.dart';

import 'cover_tint.dart';
import 'panorama.dart';
import 'src/rust/api.dart';
import 'strings.dart';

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
  // A replacement evicts FileImage but keeps its path. Bind the mounted
  // thumbnail to the reloaded instance so it resolves the new image stream.
  Widget build(BuildContext context) =>
      _Cover(key: ObjectKey(row), id: row.id, path: row.coverPath);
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
              current: current,
              recent: recent,
              onSelect: widget.onSelect,
              onPreview: (row) {
                if (preview != row) setState(() => preview = row);
              },
              coverPath: coverPath,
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
    final cover = _Cover(
      key: ValueKey(current.id),
      id: current.id,
      path: coverPath,
    );
    final image = cover.image;
    final panorama = image == null && preview == null;
    // Fade the tint with its cover, never over the next instance's artwork.
    final scene = panorama
        ? cover
        : CoverTint(
            key: cover.key,
            palette: image == null ? null : coverPalette(image),
            raised: raised,
            child: cover,
          );
    final still = context.disableAnimations
        ? scene
        : PageTransitionSwitcher(
            duration: const Duration(milliseconds: 180),
            layoutBuilder: (entries) =>
                Stack(fit: StackFit.expand, children: entries),
            transitionBuilder: (child, animation, _) =>
                FadeTransition(opacity: animation, child: child),
            child: scene,
          );
    if (!panorama) return still;
    return CoverTint(
      child: Panorama(
        version: current.version,
        preview: kDebugMode && const bool.fromEnvironment('DIMENSIONS_PREVIEW'),
        fallback: still,
      ),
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
          '${current.fabric ? 'Fabric' : tr('Vanilla', '原版')}   ·   ${current.version}',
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
                onPressed: onPlay,
                style: ButtonStyle.from(
                  foregroundColor: const Color(0xff12132a),
                  backgroundColor: _white,
                  disabledForegroundColor: const Color(0xcfffffff),
                  disabledBackgroundColor: const Color(0x523e4059),
                  minimumSize: Size(compact ? 156 : 182, height),
                  fixedSize: Size.fromHeight(height),
                  padding: EdgeInsets.symmetric(horizontal: compact ? 18 : 28),
                  textStyle: TextStyle(
                    fontSize: compact ? 18 : 20,
                    fontWeight: FontWeight.w700,
                  ),
                ),
                icon: const GlyphIcon(_play, size: 21),
                label: FittedBox(
                  fit: BoxFit.scaleDown,
                  child: Text(playLabel, maxLines: 1),
                ),
              ),
            ),
            IconButton(
              tooltip: tr('Edit Instance', '编辑实例'),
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
  void _scrub(double x, double width) {
    final position = ((x / width - .5) / .82).clamp(0.0, _count - 1.0);
    final slot = position.round();
    if (!context.disableAnimations && _position != position) {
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
    final duration = _position == null
        ? context.motionDuration(const Duration(milliseconds: 140))
        : Duration.zero;
    assert(_first >= 0 && _first + count <= widget.recent.length);
    assert(width * spans <= widget.width + .001);

    Widget card(int slot) {
      final item = widget.recent[_first + slot];
      final selected = item.id == widget.current.id;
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
                  tr('Recently Played', '最近游玩'),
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
                  tr('Previous Instances', '上一组实例'),
                  Glyphs.chevronBack,
                  math.max(0, _first - count),
                ),
                _pageButton(
                  tr('Next Instances', '下一组实例'),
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
        onHover: (value) => setState(() => _hovered = value ? item.id : null),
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
            _Cover(
              id: item.id,
              path: selected ? widget.coverPath : item.coverPath,
            ),
            control,
          ],
        ),
      ),
    );
  }

  Widget _pageButton(String label, Glyph glyph, int start) => IconButton(
    tooltip: label,
    onPressed: start == _first ? null : () => setState(() => _first = start),
    style: ButtonStyle.from(
      foregroundColor: _white,
      disabledForegroundColor: const Color(0x66ffffff),
    ),
    icon: GlyphIcon(glyph, size: 18),
  );
}

class _Cover extends StatelessWidget {
  _Cover({super.key, required this.id, required String? path})
    : image = path == null ? null : FileImage(File(path));

  final String id;
  final FileImage? image;

  @override
  Widget build(BuildContext context) {
    final provider = image;
    final landscape = CustomPaint(painter: _Horizon(id));
    return RepaintBoundary(
      child: provider == null
          ? landscape
          : Image(
              image: provider,
              fit: BoxFit.cover,
              excludeFromSemantics: true,
              frameBuilder: (context, child, frame, synchronous) =>
                  frame == null ? landscape : child,
              errorBuilder: (context, error, stack) => landscape,
            ),
    );
  }
}

// One square grid for the sky, terrain and silhouettes, including portrait cards.
class _Skyline {
  _Skyline(this.seed, this.w, this.h)
    : biome = seed % _Horizon._skies.length,
      face = Rect.fromCenter(
        center: Offset(
          (w * (.28 + .44 * (seed % 17) / 16)).roundToDouble(),
          (h * (.23 + (seed % 5) * .023)).roundToDouble(),
        ),
        width: 14,
        height: 14,
      );

  final int seed, biome;
  final double w, h;
  final Rect face;

  double ground(double x, int layer) {
    final t = x / w;
    final phase = seed * .37 + layer * 4;
    final slope = math.sin(t * 7 + phase);
    final detail = math.sin(t * 17 + phase);
    final wave = switch (biome) {
      0 => slope * .065 + detail.abs() * .14 - .07,
      1 => slope * .06 + detail * .026,
      2 =>
        ui.clampDouble(slope * 4, -1, 1) * .074 + (detail * 2).round() * .012,
      _ => slope * .05 - ui.clampDouble((detail - .6) * 3, 0, 1) * .11 + .024,
    };
    final level =
        .46 +
        layer * .116 +
        wave * (1 - layer * .15) +
        .01 * math.sin(t * 49 + phase);
    // Leave a band of clear sky under the entire square, even at a peak.
    final distance = math.max(0.0, math.max(face.left - x, x - face.right));
    return math
        .max(level * h, face.bottom + 4 - distance * .45)
        .roundToDouble();
  }
}

class _Horizon extends CustomPainter {
  const _Horizon(this.id);

  final String id;

  // Matching miniature and full-size skies, independent of library order.
  static const _skies = [
    (
      Color(0xff172455),
      Color(0xff547cbc),
      Color(0xffa3f3df),
      Color(0xff1a285c),
    ),
    (
      Color(0xff0c536f),
      Color(0xff61c4cb),
      Color(0xffffe6a3),
      Color(0xff14405a),
    ),
    (
      Color(0xff503566),
      Color(0xffea7779),
      Color(0xffffcf8b),
      Color(0xff542554),
    ),
    (
      Color(0xff201643),
      Color(0xff6957aa),
      Color(0xffffaed2),
      Color(0xff322359),
    ),
  ];

  static final _tested = _testSkyline();

  @override
  void paint(Canvas canvas, Size size) {
    if (size.isEmpty) return;
    assert(_tested);
    var seed = 0;
    for (final unit in id.codeUnits) {
      seed = (seed * 31 + unit) & 0xffff;
    }
    final unit = size.shortestSide / 96;
    final w = size.width / unit, h = size.height / unit;
    final scene = _Skyline(seed, w, h);
    final (zenith, sky, horizon, ink) = _skies[scene.biome];
    final night = scene.biome == 0 || scene.biome == 3;
    final face = scene.face;
    final bounds = Rect.fromLTWH(0, 0, w, h);
    canvas.save();
    canvas.scale(unit);
    canvas.clipRect(bounds, doAntiAlias: false);
    final paint = Paint()..isAntiAlias = false;
    canvas.drawRect(
      bounds,
      paint
        ..shader = ui.Gradient.linear(
          Offset.zero,
          Offset(0, h),
          [zenith, sky, horizon, sky],
          const [0, .31, .54, 1],
        ),
    );
    canvas.drawRect(
      bounds,
      paint
        ..shader = ui.Gradient.radial(
          face.center,
          43,
          [
            const Color(0xbfffffff),
            horizon.withAlpha(78),
            horizon.withAlpha(0),
          ],
          const [0, .43, 1],
        ),
    );
    paint.shader = null;
    if (night) {
      final stars = Path();
      for (var i = 0; i < 32; i++) {
        final x = ((i * 73 + seed) % 157) / 157;
        final y = ((i * i * 13 + seed) % 89) / 240;
        final edge = math.max(.75 / unit, i % 5 == 0 ? .4 : .23);
        stars.addRect(Rect.fromLTWH(x * w, y * h, edge, edge));
      }
      canvas.drawPath(stars, paint..color = const Color(0xb3ffffff));
    }
    final mist = Color.lerp(horizon, _white, .68)!;
    for (final (cx, cy, span) in const [
      (.08, .26, 22),
      (.56, .12, 15),
      (.91, .32, 20),
    ]) {
      final x = (w * cx - span / 2).roundToDouble();
      final y = (h * cy + seed % 4 - 2).roundToDouble();
      paint.color = mist.withAlpha(night ? 31 : 60);
      canvas.drawRect(Rect.fromLTWH(x, y, span.toDouble(), 2), paint);
      canvas.drawRect(Rect.fromLTWH(x + 4, y - 2, span - 9.0, 2), paint);
      canvas.drawRect(Rect.fromLTWH(x + 6, y - 3, 4, 1), paint);
      canvas.drawRect(
        Rect.fromLTWH(x + 3, y + 2, span - 1.0, 1),
        paint..color = mist.withAlpha(night ? 50 : 86),
      );
    }
    if (!night) {
      canvas.drawRect(face.inflate(2), paint..color = const Color(0x42fff299));
    }
    canvas.drawRect(
      face,
      paint..color = night ? const Color(0xffdce9ff) : const Color(0xfffffff2),
    );
    if (night) {
      paint.color = const Color(0x38605eab);
      for (final (x, y, n) in const [
        (2, 3, 3.0),
        (4, 6, 2.0),
        (9, 2, 2.0),
        (7, 9, 3.0),
        (10, 7, 2.0),
      ]) {
        canvas.drawRect(
          Rect.fromLTWH(face.left + x, face.top + y, n, n),
          paint,
        );
      }
    }

    final ridge = Path();
    for (var layer = 0; layer < 4; layer++) {
      final step = math.max(layer < 2 ? 1 : 2, (w / 240).ceil());
      ridge.reset();
      ridge.moveTo(0, h);
      for (var x = 0.0; x < w; x += step) {
        final y = scene.ground(x, layer);
        ridge.lineTo(x, y);
        ridge.lineTo(x + step, y);
      }
      ridge.lineTo(w, h);
      ridge.close();
      if (layer == 1) {
        final left = face.center.dx > w / 2;
        _cluster(ridge, scene, layer, step, left ? .34 : .08);
        _cluster(ridge, scene, layer, step, left ? .92 : .66);
      } else if (layer == 2) {
        _cluster(ridge, scene, layer, step, .14);
        _cluster(ridge, scene, layer, step, .88);
      }
      final tint = Color.lerp(horizon, ink, const [.41, .65, .84, 1.0][layer])!;
      final base = .46 + layer * .116;
      paint.shader = ui.Gradient.linear(
        Offset(0, h * (base - .07)),
        Offset(0, h * (base + .12)),
        [
          tint,
          Color.lerp(tint, layer < 2 ? horizon : const Color(0xff090f27), .42)!,
        ],
      );
      canvas.drawPath(ridge, paint..color = _white);
    }
    canvas.restore();
  }

  static void _cluster(
    Path path,
    _Skyline scene,
    int layer,
    int step,
    double anchor,
  ) {
    final scale = layer.toDouble();
    final rock = scene.biome >= 2;
    final group = anchor < .5
        ? const [(-6, 7), (0, 10), (5, 6)]
        : const [(-6, 6), (0, 9)];
    for (final (offset, height) in group) {
      final x = (anchor * scene.w + offset * scale).roundToDouble();
      final top = scene.ground(x - x % step, layer) - height * scale;
      void block(int dx, int dy, int width, int rows) {
        path.addRect(
          Rect.fromLTWH(
            x + dx * scale,
            top + dy * scale,
            width * scale,
            rows * scale,
          ),
        );
      }

      // Extend the base into the same filled path so steep steps cannot detach it.
      path.addRect(
        Rect.fromLTRB(
          x - (rock ? scale : 0),
          top + scale,
          x + (rock ? 2 : 1) * scale,
          scene.h,
        ),
      );
      switch (scene.biome) {
        case 0: // Spruce
          block(0, 0, 1, 1);
          block(-1, 1, 3, 2);
          block(-2, 3, 5, 2);
          if (height >= 9) block(-2, 6, 5, 2);
        case 1: // Oak
          block(-1, 0, 3, 1);
          block(-2, 1, 5, 3);
          block(-1, 4, 3, 1);
        case 2: // Caprock
          block(-2, 0, 5, 2);
          block(-2, height - 3, 5, 4);
        default: // Basalt
          block(0, 0, 1, 1);
          block(-2, 3, 2, height - 2);
      }
    }
  }

  @override
  bool shouldRepaint(_Horizon oldDelegate) => oldDelegate.id != id;
}

bool _testSkyline() {
  for (var seed = 0; seed < 20; seed++) {
    final wide = _Skyline(seed, 168, 96);
    final card = _Skyline(seed, 96, 127);
    assert(
      (wide.face.center.dx / wide.w - card.face.center.dx / card.w).abs() < .01,
    );
    assert(
      (wide.face.center.dy / wide.h - card.face.center.dy / card.h).abs() < .01,
    );
    for (final scene in [wide, card]) {
      for (var x = scene.face.left - 1; x <= scene.face.right; x++) {
        assert(scene.ground(x, 0) >= scene.face.bottom + 2);
      }
    }
  }
  return true;
}
