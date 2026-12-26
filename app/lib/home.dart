import 'dart:io';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/widgets.dart';
import 'package:prism_ui/icons/icons.dart';
import 'package:prism_ui/prism_ui.dart';

import 'src/rust/api.dart';
import 'strings.dart';
import 'panorama.dart';

import 'package:flutter/foundation.dart' show kDebugMode;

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

class Home extends StatelessWidget {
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
  Widget build(BuildContext context) => Stack(
    fit: StackFit.expand,
    children: [
      if (coverPath != null)
        _Cover(id: current.id, path: coverPath)
      else
        Panorama(
          version: current.version,
          preview:
              kDebugMode && const bool.fromEnvironment('DIMENSIONS_PREVIEW'),
          fallback: _Cover(id: current.id, path: null),
        ),
      const DecoratedBox(
        decoration: BoxDecoration(
          gradient: LinearGradient(
            begin: Alignment.topCenter,
            end: Alignment.bottomCenter,
            colors: [
              Color(0x73040816),
              Color(0x000b091c),
              Color(0x000b091c),
              Color(0x890b091c),
              Color(0xe60b091c),
            ],
            stops: [0, .18, .34, .72, 1],
          ),
        ),
      ),
      LayoutBuilder(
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
                  onSelect: onSelect,
                  coverPath: coverPath,
                  width: size.width * (stacked ? .88 : .49),
                  height: ui.clampDouble(
                    size.height * (stacked ? .23 : .29),
                    120,
                    240,
                  ),
                );
          return Padding(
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
          );
        },
      ),
    ],
  );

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
    required this.coverPath,
    required this.width,
    required this.height,
  });

  final Instance current;
  final List<Instance> recent;
  final ValueChanged<Instance> onSelect;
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
    if (oldWidget.current.id != widget.current.id ||
        _capacity(oldWidget.width) != _capacity(widget.width) ||
        oldWidget.recent.length != widget.recent.length) {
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
    final front = _hovered ?? _focused ?? widget.current.id;
    final duration = context.motionDuration(const Duration(milliseconds: 170));
    assert(_first >= 0 && _first + count <= widget.recent.length);
    assert(width * spans <= widget.width + .001);

    Widget card(int slot) {
      final item = widget.recent[_first + slot];
      final selected = item.id == widget.current.id;
      final tilt = count == 1 ? 0.0 : const [-6.0, 2.5, -3.5, 5.5][slot];
      return Positioned(
        key: ValueKey(item.id),
        left: slot * width * .82,
        bottom: 0,
        width: width,
        height: height,
        child: AnimatedSlide(
          offset: Offset(0, selected ? -.075 : 0),
          duration: duration,
          curve: Curves.easeOut,
          child: AnimatedRotation(
            turns: selected ? 0 : tilt / 360,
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
  const _Cover({required this.id, required this.path});

  final String id;
  final String? path;

  @override
  Widget build(BuildContext context) {
    final file = path;
    final landscape = CustomPaint(painter: _Horizon(id));
    return RepaintBoundary(
      child: file == null
          ? landscape
          : Image.file(
              File(file),
              fit: BoxFit.cover,
              excludeFromSemantics: true,
              frameBuilder: (context, child, frame, synchronous) =>
                  frame == null ? landscape : child,
              errorBuilder: (context, error, stack) => landscape,
            ),
    );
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

  @override
  void paint(Canvas canvas, Size size) {
    if (size.isEmpty) return;
    var seed = 0;
    for (final unit in id.codeUnits) {
      seed = (seed * 31 + unit) & 0xffff;
    }
    final biome = seed % _skies.length;
    final (zenith, sky, horizon, ink) = _skies[biome];
    final night = biome == 0 || biome == 3;
    final w = size.width;
    final h = size.height;
    final bounds = Offset.zero & size;
    final light = Offset(
      w * (.28 + .44 * (seed % 17) / 16),
      h * (.23 + (seed % 5) * .023),
    );
    final pixel = size.shortestSide * .018;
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
          light,
          pixel * 25,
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
      for (var i = 0; i < 48; i++) {
        final x = ((i * 73 + seed) % 157) / 157;
        final y = ((i * i * 13 + seed) % 89) / 240;
        final edge = math.max(1.0, pixel * (i % 5 == 0 ? .23 : .13));
        stars.addRect(Rect.fromLTWH(x * w, y * h, edge, edge));
      }
      canvas.drawPath(stars, paint..color = const Color(0xb3ffffff));
    }
    final face = Rect.fromCenter(
      center: light,
      width: pixel * 8,
      height: pixel * 8,
    );
    if (!night) {
      canvas.drawRect(
        face.inflate(pixel),
        paint..color = const Color(0x42fff299),
      );
    }
    canvas.drawRect(
      face,
      paint..color = night ? const Color(0xffdce9ff) : const Color(0xfffffff2),
    );
    if (night) {
      paint.color = const Color(0x38605eab);
      for (final (x, y, n) in const [
        (1, 2, 2),
        (2, 4, 1),
        (5, 1, 1),
        (4, 5, 2),
        (6, 4, 1),
      ]) {
        canvas.drawRect(
          Rect.fromLTWH(
            face.left + pixel * x,
            face.top + pixel * y,
            n * pixel,
            n * pixel,
          ),
          paint,
        );
      }
    }

    final ridge = Path();
    for (var layer = 0; layer < 4; layer++) {
      final columns = ui
          .clampDouble(w / (pixel * (.76 + layer * .19)), 32, 180)
          .round();
      final step = w / columns;
      final phase = seed * .37 + layer * 4;
      ridge.reset();
      ridge.moveTo(0, h);
      for (var i = 0; i < columns; i++) {
        final x = i / columns;
        final slope = math.sin(x * 7 + phase);
        final detail = math.sin(x * 19 + phase);
        final wave = switch (biome) {
          0 => detail.abs() * .105 + slope * .07 - .05,
          1 => slope * .07 + detail * .03,
          2 => ui.clampDouble(slope * 3, -1, 1) * .075 + detail * .025,
          _ => slope * .095 + detail * .04,
        };
        final level =
            .47 + layer * .115 + wave + .012 * math.sin(x * 51 + phase);
        // Lower distant peaks near the light so the whole square stays visible.
        final valley = face.bottom + pixel * 2 - (x * w - light.dx).abs() * .36;
        final y = (math.max(level * h, valley) / step).round() * step;
        ridge.lineTo(i * step, y);
        ridge.lineTo((i + 1) * step, y);
      }
      ridge.lineTo(w, h);
      ridge.close();
      final tint = Color.lerp(horizon, ink, .46 + layer * .18)!;
      canvas.drawPath(
        ridge,
        paint
          ..shader = ui.Gradient.linear(
            Offset(0, h * (.35 + layer * .115)),
            Offset(0, h * (.7 + layer * .115)),
            [tint, Color.lerp(tint, ink, .68)!],
          ),
      );
    }
  }

  @override
  bool shouldRepaint(_Horizon oldDelegate) => oldDelegate.id != id;
}
