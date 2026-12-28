import 'package:flutter/widgets.dart';
import 'package:prism_ui/prism_ui.dart';

import 'identity.dart';
import 'strings.dart';

String gameKind(String kind) => switch (kind) {
  'release' => tr('Release', '正式版'),
  'snapshot' => tr('Snapshot', '快照'),
  'old_alpha' => 'Alpha',
  'old_beta' => 'Beta',
  'experiment' => tr('Experiments', '实验性版本'),
  _ => kind,
};

class VersionFilters extends StatelessWidget {
  const VersionFilters({
    super.key,
    required this.selected,
    required this.onToggle,
  });
  final Set<String> selected;
  final ValueChanged<String> onToggle;

  static const _kinds = [
    'release',
    'snapshot',
    'old_beta',
    'old_alpha',
    'experiment',
  ];
  static const _mark = 28.0, _end = 4.0;

  @override
  Widget build(BuildContext context) {
    final style = AppTextStyle.footnote.of(context);
    final labels = _kinds.map(gameKind).toList(growable: false);
    final measure = TextPainter(
      textDirection: Directionality.of(context),
      textScaler: MediaQuery.textScalerOf(context),
      locale: Localizations.maybeLocaleOf(context),
      maxLines: 1,
    );
    var widest = 0.0;
    for (final label in labels) {
      measure.text = TextSpan(text: label, style: style);
      measure.layout();
      if (measure.width > widest) widest = measure.width;
    }
    measure.dispose();
    final minWidth = widest.ceilToDouble() + _mark + _end;
    return LayoutBuilder(
      builder: (context, box) {
        final count = labels.length;
        final columns = (box.maxWidth ~/ minWidth).clamp(1, count);
        final first = (count - 1) % columns + 1;
        Widget row(int start, int size) => Row(
          children: [
            for (var i = start; i < start + size; i++)
              Expanded(child: _option(_kinds[i], labels[i], style)),
            if (size < columns) Spacer(flex: columns - size),
          ],
        );
        return Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            row(0, first),
            for (var start = first; start < count; start += columns)
              row(start, columns),
          ],
        );
      },
    );
  }

  Widget _option(String kind, String label, TextStyle style) {
    final checked = selected.contains(kind);
    void toggle() => onToggle(kind);
    return ChoiceSurface(
      onPressed: toggle,
      fill: const Color(0x00000000),
      selected: checked,
      shape: AppShape.all(8),
      child: Row(
        children: [
          ExcludeFocus(
            child: ExcludeSemantics(
              child: IgnorePointer(
                child: SizedBox(
                  width: _mark,
                  height: 32,
                  child: OverflowBox(
                    maxWidth: 48,
                    maxHeight: 48,
                    child: Checkbox(value: checked, onChanged: (_) => toggle()),
                  ),
                ),
              ),
            ),
          ),
          Flexible(child: Text(label, style: style)),
          const SizedBox(width: _end),
        ],
      ),
    );
  }
}
