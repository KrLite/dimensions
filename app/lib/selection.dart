import 'package:flutter/widgets.dart';
import 'package:prism_ui/prism_ui.dart';

extension SelectionColors on ColorScheme {
  Color choiceFill(bool selected, {bool solid = false}) {
    if (solid) return selected ? primary : secondaryContainer;
    return selected ? primaryContainer : SurfaceLevel.card.colorOf(this);
  }
}
