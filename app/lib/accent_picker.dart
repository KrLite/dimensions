part of 'main.dart';

const _palette = Glyph([
  GlyphPath(
    'M12 3 C0 3 0 21 12 21 Q15 21 14 18 Q13 15 16 15 H18 Q22 15 21 11 Q20 3 12 3 Z',
    role: GlyphRole.line,
  ),
  GlyphCircle(7, 12, 1, role: GlyphRole.line),
  GlyphCircle(10, 8, 1, role: GlyphRole.line),
  GlyphCircle(15, 8, 1, role: GlyphRole.line),
]);

class _AccentPicker extends StatelessWidget {
  const _AccentPicker({
    required this.selected,
    required this.hue,
    required this.select,
    required this.commit,
  });
  final Accent selected;
  final int hue;
  final ValueChanged<Accent> select;
  final ValueChanged<int> commit;

  @override
  Widget build(BuildContext context) {
    final colors = context.colorScheme;
    final custom = selected == Accent.custom;
    return Padding(
      padding: const EdgeInsets.fromLTRB(16, 0, 16, 10),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _SettingHeading(
            _palette,
            t.preferences.accent,
            trailing: [
              Text(
                custom ? '${selected.label} $hue°' : selected.label,
                style: context.listSubtitleStyle,
              ),
            ],
          ),
          Row(
            spacing: 6,
            children: [
              for (final option in Accent.values)
                Expanded(
                  child: AspectRatio(
                    aspectRatio: 1,
                    child: Tooltip(
                      message: option.label,
                      child: ChoiceSurface(
                        shape: AppShape.full,
                        fill: Colors.transparent,
                        selected: selected == option,
                        onPressed: () => select(option),
                        child: AnimatedContainer(
                          duration: context.motionDuration(
                            const Duration(milliseconds: 160),
                          ),
                          padding: const EdgeInsets.all(3),
                          decoration: BoxDecoration(
                            shape: BoxShape.circle,
                            border: Border.all(
                              width: 2,
                              color: option == selected
                                  ? colors.primary
                                  : Colors.transparent,
                            ),
                          ),
                          child: DecoratedBox(
                            decoration: BoxDecoration(
                              shape: BoxShape.circle,
                              color: option == Accent.custom && !custom
                                  ? colors.onSurface.withValues(alpha: .12)
                                  : accentAt(option.hue ?? hue),
                            ),
                            child: Center(
                              child: option == Accent.custom && !custom
                                  ? GlyphIcon(
                                      const Glyph([
                                        GlyphPath(
                                          'M5 12 H19 M12 5 V19',
                                          role: GlyphRole.line,
                                        ),
                                      ]),
                                      size: 18,
                                      color: colors.onSurface,
                                    )
                                  : option == selected
                                  ? const GlyphIcon(
                                      Glyphs.check,
                                      color: Colors.white,
                                      size: 18,
                                    )
                                  : null,
                            ),
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
            ],
          ),
          MotionSize(
            duration: const Duration(milliseconds: 220),
            child: custom
                ? Padding(
                    padding: const EdgeInsets.only(top: 8),
                    child: Semantics(
                      label: t.preferences.hue,
                      child: Slider(
                        max: 360,
                        divisions: 360,
                        value: hue.toDouble(),
                        shape: const _HueShape(),
                        onChanged: (value) => _huePreview.value = value.round(),
                        onChangeEnd: (value) => commit(value.round()),
                      ),
                    ),
                  )
                : const SizedBox.shrink(),
          ),
        ],
      ),
    );
  }
}

class _HueShape extends SliderShape {
  const _HueShape();
  static final _ramp = [for (var hue = 0; hue <= 360; hue += 3) accentAt(hue)];
  static final _stops = [for (var hue = 0; hue <= 360; hue += 3) hue / 360];
  @override
  double get height => 36;
  @override
  double get thumbInset => 13;
  @override
  void paint(
    Canvas canvas,
    Size size, {
    required double value,
    required double activation,
    required bool enabled,
    required int? divisions,
    required TextDirection textDirection,
  }) {
    final track = Rect.fromLTRB(
      thumbInset,
      size.height / 2 - 8,
      size.width - thumbInset,
      size.height / 2 + 8,
    );
    final from = textDirection == TextDirection.ltr
        ? track.centerLeft
        : track.centerRight;
    final to = textDirection == TextDirection.ltr
        ? track.centerRight
        : track.centerLeft;
    final bounds = Rect.fromLTRB(
      track.left - 8,
      track.top,
      track.right + 8,
      track.bottom,
    );
    canvas.drawRRect(
      RRect.fromRectAndRadius(bounds, const Radius.circular(8)),
      Paint()..shader = ui.Gradient.linear(from, to, _ramp, _stops),
    );
    final thumb = Offset.lerp(from, to, value)!;
    final radius = 10 + activation * 1.5;
    canvas.drawCircle(
      thumb,
      radius + 1,
      Paint()..color = const Color(0x52000000),
    );
    canvas.drawCircle(thumb, radius, Paint()..color = Colors.white);
    canvas.drawCircle(
      thumb,
      radius - 3,
      Paint()..color = accentAt((value * 360).round()),
    );
  }
}
