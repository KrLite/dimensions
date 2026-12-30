part of 'main.dart';

extension _InspectorContent on _LibraryState {
  Widget inspectorContent(Instance row, VoidCallback close) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    spacing: 10,
    children: [
      _inspectorHeader(
        cover: InstanceArt(row: row),
        icon: Tooltip(
          message: t.library.showOnHome,
          child: ChoiceSurface(
            shape: AppShape.md,
            fill: Colors.transparent,
            onPressed: () => widget.onHome(row),
            child: InstanceIcon(
              layouts[row.id]?.icon ?? 'grass',
              size: 54,
              preview: _preview,
            ),
          ),
        ),
        name: row.name,
        subtitle: _description(row),
        close: close,
        action: _playControl(row),
      ),
      Expanded(
        child: _InspectorPages(
          row: row,
          library: widget,
          tab: tab,
          onChanged: (value) => updateCatalog(() => tab = value),
          editor: (key) => _Editor(
            key: key,
            row: row,
            locked: widget.locked,
            guard: widget.guard,
            onSave: (name, memory) => update(row, name: name, memory: memory),
            onCover: () => widget.onHome(row),
            onPin: () => update(row, pin: !row.pinned),
            onCopySettings: () => duplicate(row, entire: false),
            onDuplicate: () => duplicate(row, entire: true),
            branchItems: () => branchItems(row),
            onArchive: () => setArchived([row.id], true),
            verify: () => widget.onPlay(row, mode: LaunchMode.verify),
            refresh: widget.onChange,
          ),
        ),
      ),
    ],
  );

  Widget _inspectorHeader({
    required Widget cover,
    required Widget icon,
    required String name,
    required String subtitle,
    required VoidCallback close,
    required Widget action,
    Widget? status,
  }) => ClipRRect(
    borderRadius: BorderRadius.circular(20),
    child: Stack(
      children: [
        Positioned.fill(child: cover),
        const Positioned.fill(
          child: DecoratedBox(
            decoration: BoxDecoration(
              gradient: LinearGradient(
                begin: Alignment.topCenter,
                end: Alignment.bottomCenter,
                colors: [
                  Color(0xb0000000),
                  Color(0x90000000),
                  Color(0x20000000),
                ],
              ),
            ),
          ),
        ),
        Padding(
          padding: const EdgeInsets.all(12),
          child: Column(
            spacing: 16,
            crossAxisAlignment: CrossAxisAlignment.end,
            children: [
              Row(
                spacing: 10,
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  ClipRSuperellipse(borderRadius: AppRadius.md, child: icon),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      spacing: 2,
                      children: [
                        TooltipLabel(
                          name,
                          maxLines: 1,
                          style: Theme.of(context).displayTextStyle.copyWith(
                            fontWeight: FontWeight.bold,
                            fontSize: 20,
                            color: Colors.white,
                          ),
                        ),
                        if (subtitle != name)
                          TooltipLabel(
                            subtitle,
                            maxLines: 1,
                            style: context.listSubtitleStyle.copyWith(
                              color: Colors.white,
                            ),
                          ),
                      ],
                    ),
                  ),
                  IconButton(
                    style: ButtonStyle.from(
                      backgroundColor: const Color(0x99000000),
                      foregroundColor: Colors.white,
                    ),
                    icon: const GlyphIcon(Tabler.x, size: 18),
                    tooltip: t.common.close,
                    onPressed: close,
                  ),
                ],
              ),
              if (status == null)
                action
              else
                Row(
                  spacing: 8,
                  children: [
                    Expanded(child: status),
                    Flexible(
                      child: Align(
                        alignment: AlignmentDirectional.centerEnd,
                        child: action,
                      ),
                    ),
                  ],
                ),
            ],
          ),
        ),
      ],
    ),
  );

  Widget _playControl(Instance row) {
    final account = widget.account;
    final signedIn = account != null;
    final alternate = signedIn ? t.library.playOffline : t.library.playDemo;
    final options = t.library.launchOptions;
    final locked = widget.locked;
    void play() => widget.onPlay(row);

    void showOptions(BuildContext anchor) {
      final origin = sourceFocus;
      PopupMenuItem item(
        String label,
        Glyph icon,
        VoidCallback action, {
        bool separate = false,
      }) => PopupMenuItem(
        label: label,
        glyph: icon,
        section: separate ? const PopupMenuSection() : null,
        onPressed: () {
          if (!anchor.mounted ||
              !_menusEnabled ||
              !inspectorOpen ||
              widget.current?.id != row.id ||
              widget.account?.id != account?.id) {
            return;
          }
          // The popup still owns keyboard focus when it dispatches the pick.
          pointerOrigin = origin;
          try {
            action();
          } finally {
            pointerOrigin = null;
          }
        },
      );
      _openMenu(
        anchor,
        options,
        (_) => PopupMenu(
          items: [
            item(
              signedIn ? t.resources.launch : t.common.signIn,
              Tabler.playerPlay,
              play,
            ),
            item(
              alternate,
              Tabler.user,
              () => widget.onPlay(
                row,
                mode: signedIn ? LaunchMode.offline : LaunchMode.demo,
              ),
            ),
            if (signedIn)
              item(
                t.library.chooseServer,
                Tabler.world,
                () => joinServer(row),
                separate: true,
              ),
          ],
        ),
      );
    }

    return _launchControl(
      label: signedIn ? t.library.play : t.common.signIn,
      play: locked ? null : play,
      options: options,
      showOptions: showOptions,
    );
  }
}

ButtonStyle _inspectorFooterStyle(BuildContext context) => ButtonStyle.from(
  backgroundColor: context.colorScheme.secondaryContainer,
  foregroundColor: context.colorScheme.onSecondaryContainer,
  padding: const EdgeInsets.symmetric(horizontal: 16),
);

Widget _launchControl({
  required String label,
  required VoidCallback? play,
  required String options,
  required void Function(BuildContext)? showOptions,
}) {
  final locked = play == null;
  const outer = Radius.circular(20);
  const inner = Radius.circular(5);
  ButtonStyle style({required bool menu}) => ButtonStyle.from(
    foregroundColor: const Color(0xff12132a),
    backgroundColor: Colors.white,
    disabledForegroundColor: const Color(0xcfffffff),
    disabledBackgroundColor: const Color(0x903e4059),
    shape: AppShape.of(
      BorderRadius.horizontal(
        left: menu ? inner : outer,
        right: menu || showOptions == null ? outer : inner,
      ),
    ),
    padding: menu ? null : const EdgeInsets.symmetric(horizontal: 16),
  );
  return Row(
    key: ValueKey(locked),
    mainAxisSize: MainAxisSize.min,
    spacing: 2,
    children: [
      Flexible(
        child: FilledButton.icon(
          style: style(menu: false),
          onPressed: play,
          icon: const GlyphIcon(Tabler.playerPlayFilled, size: 15),
          label: Text(label, maxLines: 1, overflow: TextOverflow.ellipsis),
        ),
      ),
      if (showOptions != null)
        Builder(
          builder: (anchor) => IconButton.filled(
            style: style(menu: true),
            tooltip: options,
            onPressed: locked ? null : () => showOptions(anchor),
            icon: const GlyphIcon(Tabler.chevronDown, size: 16),
          ),
        ),
    ],
  );
}

class _InspectorPages extends StatefulWidget {
  const _InspectorPages({
    required this.row,
    required this.library,
    required this.tab,
    required this.onChanged,
    required this.editor,
  });

  final Instance row;
  final _Library library;
  final _Tab tab;
  final ValueChanged<_Tab> onChanged;
  final _Editor Function(Key) editor;

  @override
  State<_InspectorPages> createState() => _InspectorPagesState();
}

class _InspectorPagesState extends State<_InspectorPages> {
  final editorKey = GlobalKey<_EditorState>();

  // The embedded gallery leaves the library's last content tab intact.
  bool screenshots = false;

  void select(_Tab? value) {
    final gallery = value == null;
    if (screenshots != gallery) setState(() => screenshots = gallery);
    if (value != null && value != widget.tab) widget.onChanged(value);
  }

  @override
  Widget build(BuildContext context) {
    final row = widget.row;
    final library = widget.library;
    final editor = widget.editor(editorKey);
    final mods = row.supportsMods;
    final resources = mods && widget.tab != _Tab.packs ? _Tab.mods : _Tab.packs;
    final active = screenshots
        ? null
        : widget.tab == _Tab.mods
        ? resources
        : widget.tab;
    final tabs = [
      (_Tab.settings, t.common.settings, Tabler.settings),
      (resources, t.library.packs, Tabler.stack2),
      (_Tab.worlds, t.library.worlds, Tabler.deviceFloppy),
      (_Tab.logs, t.library.logs, Tabler.terminal),
      (null, t.common.screenshots, Tabler.photo),
    ];
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: 10,
      children: [
        ConnectedButtonGroup(
          children: [
            for (final (value, label, icon) in tabs)
              Expanded(
                child: Tooltip(
                  message: label,
                  excludeFromSemantics: true,
                  child: ConnectedButton(
                    selected: active == value,
                    first: value == _Tab.settings,
                    last: value == null,
                    outer: 19,
                    inner: 6,
                    background: context.colorScheme.choiceFill(
                      false,
                      solid: true,
                    ),
                    semanticLabel: label,
                    onTap: () => select(value),
                    builder: (color) => SizedBox(
                      height: 38,
                      child: Center(
                        child: GlyphIcon(icon, color: color, size: 17),
                      ),
                    ),
                  ),
                ),
              ),
          ],
        ),
        if (mods && active == resources)
          SegmentedControl<_Tab>(
            segments: [
              (_Tab.mods, t.library.mods),
              (_Tab.packs, t.library.packs),
            ],
            value: resources,
            onChanged: select,
          ),
        Expanded(
          child: IndexedStack(
            index: active?.index ?? _Tab.values.length,
            children: [
              editor,
              if (mods)
                ModsPanel(
                  key: ValueKey(('mods', row.id, library.modRevision)),
                  submit: library.submit,
                  visible: library.visible && active == _Tab.mods,
                  instance: row,
                  preview: _preview,
                  locked: library.locked,
                )
              else
                const SizedBox.shrink(),
              if (active == _Tab.logs)
                _Logs(
                  key: ValueKey((row.id, library.modRevision)),
                  row: row,
                  locked: library.locked,
                  submit: library.submit,
                )
              else
                const SizedBox.shrink(),
              if (active == _Tab.worlds)
                _Worlds(
                  key: ValueKey(('worlds', row.id)),
                  row: row,
                  rows: library.rows,
                  locked: library.locked,
                )
              else
                const SizedBox.shrink(),
              if (active == _Tab.packs)
                _Packs(key: ValueKey(row.id), row: row, locked: library.locked)
              else
                const SizedBox.shrink(),
              if (screenshots)
                _Gallery(
                  row: row,
                  onCover: (path) async {
                    await editorKey.currentState!.applyCover(row, path);
                    if (mounted) editor.onCover();
                  },
                )
              else
                const SizedBox.shrink(),
            ],
          ),
        ),
      ],
    );
  }
}
