part of 'main.dart';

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
         builder: (context) => ScrollConfiguration(
           behavior: ScrollConfiguration.of(context)
               .copyWith(scrollbars: false),
           child: PopupMenu(
             items: items,
             // Prism's default row cap doesn't count section dividers.
             maxVisibleItems:
                 items.length +
                 items.where((item) => item.section != null).length,
           ),
         ),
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
      bool danger = false,
    }) => _ContextAction(
      label,
      icon,
      () {
        if (_menusEnabled &&
            archived == row.archived &&
            widget.rows.contains(row)) {
          action();
        }
      },
      separate: separate,
      danger: danger,
    );

    _menuAt(globalPosition, [
      if (row.archived) ...[
        item(
          t.common.restore,
          Tabler.restore,
          () => setArchived([row.id], false),
        ),
        item(
          t.library.deletePermanently,
          Tabler.trash,
          () => deleteInstance(row),
          separate: true,
          danger: true,
        ),
      ] else ...[
        item(
          t.common.instanceDetails,
          Tabler.adjustments,
          () => chooseInstance(row),
        ),
        if (widget.signedIn)
          item(t.library.play, Tabler.playerPlay, () {
            if (widget.signedIn) widget.onPlay(row);
          }),
        item(
          row.pinned ? t.library.unpinFromHome : t.library.pinToHome,
          row.pinned ? Tabler.pinnedFilled : Tabler.pinned,
          () => update(row, pin: !row.pinned),
        ),
        item(
          t.common.openFolder,
          Tabler.folder,
          () => run(
            () => openFolder(preview: _preview, id: row.id, screenshots: false),
          ),
        ),
        item(
          t.library.groupSelection,
          Tabler.folder,
          () => assignGroup([row.id]),
          separate: true,
        ),
        item(
          t.library.duplicateInstance,
          Tabler.copy,
          () => duplicate(row, entire: true),
        ),
        item(
          t.library.archiveInstance,
          Tabler.archive,
          () => setArchived([row.id], true),
          separate: true,
          danger: true,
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
        Tabler.pencil,
        () => _nameGroup(group),
      ),
      _ContextAction(
        t.library.deleteGroup,
        Tabler.trash,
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
