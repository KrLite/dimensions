import 'package:flutter/widgets.dart';
import 'package:prism_ui/prism_ui.dart';

extension SelectionColors on ColorScheme {
  // Prism's default 4% overlay can disappear against elevated sheets.
  Color hoveredFill(Color base) =>
      Color.alphaBlend(onSurface.withValues(alpha: .10), base);

  Color choiceFill(bool selected, {bool solid = false}) {
    if (solid) return selected ? primary : secondaryContainer;
    return selected ? primaryContainer : SurfaceLevel.card.colorOf(this);
  }
}

class ChoiceSurface extends StatefulWidget {
  const ChoiceSurface({
    super.key,
    required this.shape,
    required this.fill,
    required this.onPressed,
    required this.child,
    this.selected = false,
    this.inert = false,
    this.padding = EdgeInsets.zero,
    this.minimum = const BoxConstraints(),
    this.onKeyEvent,
  });
  final OutlinedBorder shape;
  final Color fill;
  final VoidCallback? onPressed;
  final Widget child;
  final bool selected, inert;
  final EdgeInsets padding;
  final BoxConstraints minimum;
  final FocusOnKeyEventCallback? onKeyEvent;

  @override
  State<ChoiceSurface> createState() => _ChoiceSurfaceState();
}

class _ChoiceSurfaceState extends State<ChoiceSurface> {
  bool hovered = false;

  @override
  Widget build(BuildContext context) => MouseRegion(
    onEnter: (_) => setState(() => hovered = true),
    onExit: (_) => setState(() => hovered = false),
    child: PressSurface(
      shape: widget.shape,
      showsHover: false,
      selected: widget.selected,
      inert: widget.inert,
      minimum: widget.minimum,
      onKeyEvent: widget.onKeyEvent,
      fill: hovered && widget.onPressed != null
          ? context.colorScheme.hoveredFill(widget.fill)
          : widget.fill,
      padding: widget.padding,
      onPressed: widget.onPressed,
      child: widget.child,
    ),
  );
}
