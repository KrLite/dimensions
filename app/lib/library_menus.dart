part of 'main.dart';

const _playGlyph = Glyph([
  GlyphPath('M6 4 L20 12 L6 20 Z', role: GlyphRole.line),
]);
const _archiveGlyph = Glyph([
  GlyphBox(2, 4, 22, 9, 1, role: GlyphRole.line),
  GlyphPath('M4 9 V20 H20 V9 M10 13 H14', role: GlyphRole.line),
]);
const _renameGlyph = Glyph([
  GlyphPath(
    'M4 16 L16 4 Q17 3 18 4 L20 6 Q21 7 20 8 L8 20 L3 21 Z M14 6 L18 10',
    role: GlyphRole.line,
  ),
]);
const _deleteGlyph = Glyph([
  GlyphPath(
    'M3 6 H21 M9 6 V3 H15 V6 M5 6 L6 21 H18 L19 6 M10 10 V17 M14 10 V17',
    role: GlyphRole.line,
  ),
]);

class _ContextAction extends PopupMenuItem {
  const _ContextAction(
    String text,
    Glyph icon,
    VoidCallback action, {
    bool separate = false,
    super.danger,
  }) : super(
         label: text,
         glyph: icon,
         onPressed: action,
         section: separate ? const PopupMenuSection() : null,
       );
}

class _LibraryMenuRoute extends SelectionMenuRoute<void> {
  _LibraryMenuRoute(
    Rect anchor,
    List<_ContextAction> items, {
    required super.instant,
  }) : super(
         anchorOf: () => anchor,
         barrierLabel: t.common.close,
         builder: (_) => PopupMenu(items: items),
       );

  @override
  PopupPlacement get placement => PopupPlacement.belowPoint;
}

final _groupControl = RegExp(r'[\x00-\x1f\x7f-\x9f\u2028\u2029]');

extension _LibraryMenus on _LibraryState {
  bool get _menusEnabled =>
      mounted &&
      widget.visible &&
      instances &&
      selection == null &&
      !busy &&
      !widget.locked;

  void _menuAt(Offset globalPosition, List<_ContextAction> items) {
    final navigator = Navigator.of(context);
    final box = navigator.context.findRenderObject()! as RenderBox;
    navigator.push(
      _LibraryMenuRoute(
        box.globalToLocal(globalPosition) & Size.zero,
        items,
        instant: context.disableAnimations,
      ),
    );
  }

  void instanceMenu(Instance row, Offset globalPosition) {
    if (!_menusEnabled || archived != row.archived) return;
    _ContextAction item(
      String label,
      Glyph icon,
      VoidCallback action, {
      bool separate = false,
    }) => _ContextAction(label, icon, () {
      if (_menusEnabled &&
          archived == row.archived &&
          widget.rows.contains(row)) {
        action();
      }
    }, separate: separate);

    _menuAt(globalPosition, [
      if (row.archived)
        item(t.common.restore, _refreshIcon, () => setArchived([row.id], false))
      else ...[
        item(t.common.instanceDetails, _settings, () => chooseInstance(row)),
        if (widget.signedIn)
          item(t.library.play, _playGlyph, () {
            if (widget.signedIn) widget.onPlay(row);
          }),
        item(
          t.library.groupSelection,
          _folder,
          () => assignGroup([row.id]),
          separate: true,
        ),
        item(
          t.library.duplicateInstance,
          Glyphs.copy,
          () => duplicate(row, entire: true),
        ),
        item(
          t.library.archiveInstance,
          _archiveGlyph,
          () => setArchived([row.id], true),
          separate: true,
        ),
      ],
    ]);
  }

  bool _canEditGroup(String? previous) =>
      _menusEnabled &&
      !archived &&
      (previous == null ||
          previous.isNotEmpty && groupNames.contains(previous));

  void groupMenu(String group, Offset globalPosition) {
    if (!_canEditGroup(group)) return;
    _menuAt(globalPosition, [
      _ContextAction(
        t.library.renameGroup,
        _renameGlyph,
        () => _nameGroup(group),
      ),
      _ContextAction(
        t.library.deleteGroup,
        _deleteGlyph,
        () => _deleteGroup(group),
        danger: true,
        separate: true,
      ),
    ]);
  }

  Future<void> _deleteGroup(String group) async {
    if (!_canEditGroup(group)) return;
    final confirmed = await confirmResource(
      t.library.deleteGroup,
      t.library.deleteGroupPrompt(name: group),
      t.library.deleteGroup,
    );
    if (confirmed && _canEditGroup(group)) await editGroup(previous: group);
  }

  Future<void> addGroup() => _nameGroup(null);

  Future<void> _nameGroup(String? previous) async {
    if (!_canEditGroup(previous)) return;
    var name = previous ?? '';
    String? error;
    bool valid() =>
        name.isNotEmpty &&
        name != previous &&
        error == null &&
        !_groupControl.hasMatch(name);
    void change(String text) {
      name = text.trim();
      final length = name.runes.length;
      error = null;
      if (length > 80) {
        error = '$length/80';
      } else if (name.isNotEmpty &&
          name != previous &&
          (name == t.library.ungrouped || groupNames.contains(name))) {
        error = t.library.groupExists;
      }
    }

    final result = await showAppDialog<String>(
      context: context,
      child: StatefulBuilder(
        builder: (context, update) {
          void save() {
            if (valid() && ModalRoute.isCurrentOf(context) == true) {
              Navigator.pop(context, name);
            }
          }

          final enabled = valid();
          return CreationKeys(
            child: AlertDialog(
              title: previous == null
                  ? t.library.addGroup
                  : t.library.renameGroup,
              hasFields: true,
              actions: [
                TextButton(
                  onPressed: () => Navigator.pop(context),
                  child: Text(t.common.cancel),
                ),
                TextButton(
                  key: ValueKey(enabled),
                  onPressed: enabled ? save : null,
                  child: Text(t.common.save),
                ),
              ],
              child: Semantics(
                label: t.library.groupName,
                child: TextFormField(
                  initialValue: previous,
                  autofocus: true,
                  decoration: InputDecoration(
                    hintText: t.library.groupName,
                    errorText: error,
                  ),
                  onChanged: (text) => update(() => change(text)),
                  onEditingComplete: save,
                ),
              ),
            ),
          );
        },
      ),
    );
    if (result != null && _canEditGroup(previous)) {
      await editGroup(previous: previous, name: result);
    }
  }
}
