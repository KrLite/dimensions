import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:prism_ui/icons/icons.dart';
import 'package:prism_ui/prism_ui.dart';

import 'menu_surface.dart';
import 'selection.dart';
import 'strings.dart';
import 'tabler.dart';

class GroupCombo extends StatefulWidget {
  const GroupCombo({
    super.key,
    required this.controller,
    required this.groups,
    required this.hint,
    required this.onSubmit,
    this.autofocus = false,
  });

  final TextEditingController controller;
  final Iterable<String> groups;
  final String hint;
  final VoidCallback? onSubmit;
  final bool autofocus;

  @override
  State<GroupCombo> createState() => _GroupComboState();
}

class _GroupComboState extends State<GroupCombo> {
  static const _rowHeight = 44.0;
  final _focus = FocusNode();
  final _portal = OverlayPortalController();
  final _scroll = ScrollController(keepScrollOffset: false);
  late List<String> _groups = _names();
  List<String> _matches = const [];
  String _query = '';
  int _index = -1;

  bool get _open => _portal.isShowing && _matches.isNotEmpty;

  List<String> _names() =>
      widget.groups
          .map((name) => name.trim())
          .where((name) => name.isNotEmpty)
          .toSet()
          .toList()
        ..sort();

  List<String> _filter() => _query.isEmpty
      ? _groups
      : _groups.where((name) => name.toLowerCase().contains(_query)).toList();

  @override
  void didUpdateWidget(GroupCombo oldWidget) {
    super.didUpdateWidget(oldWidget);
    _groups = _names();
    if (!_portal.isShowing) return;
    final previous = _index;
    final highlighted = previous < 0 ? null : _matches[previous];
    _matches = _filter();
    _index = highlighted == null ? -1 : _matches.indexOf(highlighted);
    if (_index != previous) _reveal();
  }

  @override
  void dispose() {
    _focus.dispose();
    _scroll.dispose();
    super.dispose();
  }

  void _show(String text) {
    setState(() {
      _query = text.trim().toLowerCase();
      _matches = _filter();
      _index = -1;
    });
    if (_scroll.hasClients && _scroll.offset != 0) _scroll.jumpTo(0);
    // Keep the query active even if the groups haven't loaded yet.
    if (!_portal.isShowing) _portal.show();
  }

  void _showAll() {
    _focus.requestFocus();
    _show('');
  }

  void _close() {
    if (!_portal.isShowing) return;
    _portal.hide();
    setState(() {
      _matches = const [];
      _index = -1;
    });
  }

  void _choose(String name) {
    _close();
    widget.controller.value = TextEditingValue(
      text: name,
      selection: TextSelection.collapsed(offset: name.length),
    );
  }

  void _commit() {
    if (_index >= 0) {
      _choose(_matches[_index]);
      return;
    }
    _choose(widget.controller.text.trim());
    widget.onSubmit?.call();
  }

  void _move(int step) {
    if (!_open) _show('');
    setState(() {
      final from = _index < 0 && step < 0 ? 0 : _index;
      _index = (from + step) % _matches.length;
    });
    _reveal();
  }

  void _reveal() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || !_scroll.hasClients) return;
      final position = _scroll.position;
      final top = math.max(0, _index) * _rowHeight;
      final bottom = top + _rowHeight - position.viewportDimension;
      if (top < position.pixels) {
        _scroll.jumpTo(top);
      } else if (bottom > position.pixels) {
        _scroll.jumpTo(bottom);
      }
    });
  }

  KeyEventResult _key(FocusNode node, KeyEvent event) {
    final keys = HardwareKeyboard.instance;
    if (event is KeyUpEvent ||
        keys.isShiftPressed ||
        keys.isControlPressed ||
        keys.isAltPressed ||
        keys.isMetaPressed ||
        !widget.controller.value.composing.isCollapsed) {
      return KeyEventResult.ignored;
    }
    switch (event.logicalKey) {
      case LogicalKeyboardKey.arrowDown when _groups.isNotEmpty:
        _move(1);
      case LogicalKeyboardKey.arrowUp when _groups.isNotEmpty:
        _move(-1);
      case LogicalKeyboardKey.escape when _open:
        _close();
      case LogicalKeyboardKey.enter || LogicalKeyboardKey.numpadEnter:
        if (event is KeyDownEvent) _commit();
      default:
        return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) => OverlayPortal.overlayChildLayoutBuilder(
    controller: _portal,
    overlayChildBuilder: _menu,
    child: Focus(
      canRequestFocus: false,
      onKeyEvent: _key,
      onFocusChange: (focused) {
        if (!focused) _close();
      },
      child: Semantics(
        expanded: _groups.isEmpty ? null : _open,
        onExpand: _groups.isEmpty || _open ? null : _showAll,
        onCollapse: _open ? _close : null,
        child: FilledInputTheme(
          fillColor: context.colorScheme.surfaceContainerHighest,
          // Keep the standalone outline's insets even under AlertDialog.hasFields.
          contentPadding: const EdgeInsets.symmetric(
            horizontal: 12,
            vertical: 16,
          ),
          child: TextField(
            controller: widget.controller,
            focusNode: _focus,
            autofocus: widget.autofocus,
            onChanged: _show,
            onEditingComplete: _commit,
            onTapOutside: (_) => _focus.unfocus(),
            decoration: InputDecoration(
              hintText: widget.hint,
              suffixIcon: _groups.isEmpty
                  ? null
                  : ExcludeFocus(
                      child: IconButton(
                        tooltip: t.instances.chooseGroup,
                        icon: const GlyphIcon(Tabler.chevronDown, size: 18),
                        onPressed: _open && _query.isEmpty ? _close : _showAll,
                      ),
                    ),
            ),
          ),
        ),
      ),
    ),
  );

  Widget _menu(BuildContext context, OverlayChildLayoutInfo info) {
    if (_matches.isEmpty) return const SizedBox.shrink();
    final field = MatrixUtils.transformRect(
      info.childPaintTransform,
      Offset.zero & info.childSize,
    );
    final screen = info.overlaySize;
    final insets =
        MediaQuery.paddingOf(context) + MediaQuery.viewInsetsOf(context);
    final above = field.top - insets.top - 12;
    final below = screen.height - insets.bottom - field.bottom - 12;
    final ideal = _rowHeight * math.min(6, _matches.length) + 12;
    final up = below < ideal && above > below;
    final height = math.min(ideal, up ? above : below);
    if (height <= 12) return const SizedBox.shrink();
    return Positioned(
      left: field.left,
      top: up ? field.top - height - 4 : field.bottom + 4,
      width: field.width,
      height: height,
      child: TextFieldTapRegion(
        child: ExcludeFocus(
          child: MenuSurface(
            child: Padding(
              padding: const EdgeInsets.all(6),
              child: ListView.builder(
                controller: _scroll,
                padding: EdgeInsets.zero,
                itemExtent: _rowHeight,
                itemCount: _matches.length,
                itemBuilder: _row,
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _row(BuildContext context, int index) {
    final name = _matches[index];
    final active = index == _index;
    return ChoiceSurface(
      shape: AppShape.md,
      selected: active,
      fill: active
          ? context.colorScheme.primaryContainer
          : const Color(0x00000000),
      padding: const EdgeInsets.symmetric(horizontal: 12),
      onPressed: () => _choose(name),
      child: Align(
        alignment: AlignmentDirectional.centerStart,
        child: Semantics(
          liveRegion: active,
          child: Text(name, maxLines: 1, overflow: TextOverflow.ellipsis),
        ),
      ),
    );
  }
}
