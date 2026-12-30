import 'package:flutter/widgets.dart';
import 'package:prism_ui/prism_ui.dart';

import 'app_material.dart';

/// AnchoredPopupRoute stops painting its moving surface at the last frame.
/// Custom menu content must take over with the same geometry, fill and shadow.
class MenuSurface extends StatelessWidget {
  const MenuSurface({super.key, required this.child});
  final Widget child;

  @override
  Widget build(BuildContext context) =>
      FloatingPane.menu(child: Surface(child: child));
}
