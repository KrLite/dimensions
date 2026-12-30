import 'dart:math' show min;

import 'package:flutter/widgets.dart';
import 'package:prism_ui/icons/icons.dart';
import 'package:prism_ui/prism_ui.dart';

const packageGlyph = Glyph([
  GlyphPath(
    'M3 7 L12 2.5 L21 7 V17 L12 21.5 L3 17 Z M3 7 L12 11.5 L21 7 M12 11.5 V21.5',
    role: GlyphRole.line,
  ),
]);

class EmptyState extends StatelessWidget {
  const EmptyState(this.label, {super.key, required this.icon});

  final String label;
  final Glyph icon;

  @override
  Widget build(BuildContext context) => Center(
    child: Semantics(
      liveRegion: true,
      child: LayoutBuilder(
        builder: (context, constraints) {
          final style = context.listSubtitleStyle;
          final line =
              MediaQuery.textScalerOf(context).scale(style.fontSize!) *
              (style.height ?? 1.5);
          final size = min(
            56.0,
            min(constraints.maxWidth, constraints.maxHeight - line - 12),
          );
          final text = TooltipLabel(label, maxLines: 1, style: style);
          if (size < 28) return text;
          return Column(
            mainAxisSize: MainAxisSize.min,
            spacing: 12,
            children: [
              GlyphIcon(
                icon,
                size: size,
                color: context.colorScheme.onSurfaceVariant.withValues(
                  alpha: .32,
                ),
              ),
              Flexible(child: text),
            ],
          );
        },
      ),
    ),
  );
}
