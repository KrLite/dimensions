part of 'main.dart';

String _description(Instance row) => row.loader == 'Vanilla'
    ? 'Minecraft ${row.version}'
    : '${row.version} (${row.loaderLabel})';

enum _SourceAction { create, pack }

class _AddActions extends StatelessWidget {
  const _AddActions({required this.add, required this.importFolder});
  final ValueChanged<_SourceAction> add;
  final VoidCallback importFolder;

  @override
  Widget build(BuildContext context) => Row(
    spacing: 8,
    children: [
      Expanded(
        child: FilledButton(
          onPressed: () => add(_SourceAction.create),
          child: Text(tr('New Instance', '新建实例')),
        ),
      ),
      PopupAnchor(
        targetBuilder: (open) => TextButton(
          onPressed: open,
          child: Row(
            mainAxisSize: MainAxisSize.min,
            spacing: 4,
            children: [
              Text(tr('Import', '导入')),
              const GlyphIcon(Glyphs.chevronDown, size: 14),
            ],
          ),
        ),
        popupBuilder: (_) => PopupMenu(
          items: [
            PopupMenuItem(
              label: tr('Import Modpack…', '导入整合包…'),
              onPressed: () => add(_SourceAction.pack),
            ),
            PopupMenuItem(
              label: tr('Import Instance Folder…', '导入实例文件夹…'),
              onPressed: importFolder,
            ),
          ],
        ),
      ),
    ],
  );
}

class _GroupDialog extends StatefulWidget {
  const _GroupDialog();
  @override
  State<_GroupDialog> createState() => _GroupDialogState();
}

class _GroupDialogState extends State<_GroupDialog> {
  final controller = TextEditingController();
  void save() => Navigator.pop(context, controller.text.trim());

  @override
  void dispose() {
    controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: tr('Move to group', '移至分组'),
    actions: [
      TextButton(
        onPressed: () => Navigator.pop(context),
        child: Text(tr('Cancel', '取消')),
      ),
      TextButton(onPressed: save, child: Text(tr('Save', '保存'))),
    ],
    child: TextField(
      controller: controller,
      autofocus: true,
      onSubmitted: (_) => save(),
      decoration: InputDecoration(
        hintText: tr('Leave empty to ungroup', '留空取消分组'),
      ),
    ),
  );
}

typedef _Guard = Future<void> Function(Future<void> Function());

class _Library extends StatefulWidget {
  const _Library({
    super.key,
    required this.rows,
    required this.modRevision,
    required this.visible,
    required this.onRepaired,
    required this.current,
    required this.profiles,
    required this.resources,
    required this.onAccounts,
    required this.notify,
    required this.locked,
    required this.onSelect,
    required this.onHome,
    required this.onChange,
    required this.onPlay,
    required this.onDevelop,
    required this.onAdd,
    required this.guard,
  });
  final List<Instance> rows;
  final int modRevision;
  final bool visible;
  final ValueChanged<String> onRepaired;
  final Instance? current;
  final List<Profile> profiles;
  Profile? get account => profiles.where((p) => p.selected).firstOrNull;
  bool get signedIn => account != null;
  final ResourceLibraryState resources;
  final VoidCallback onAccounts;
  final ValueChanged<String> notify;
  final bool locked;
  final ValueChanged<Instance> onSelect, onHome;
  final ValueChanged<Instance> onDevelop;
  final Future<void> Function([String?]) onChange;
  final void Function(
    Instance, {
    _LaunchMode mode,
    String? server,
    WorldTarget? world,
    String? worldName,
  })
  onPlay;
  final ValueChanged<_SourceAction> onAdd;
  final _Guard guard;
  @override
  State<_Library> createState() => _LibraryState();
}

enum _Tab { settings, mods, logs, worlds, packs }

class _LibraryState extends State<_Library> {
  final search = TextEditingController();
  final catalogSearch = TextEditingController();
  final searchFocus = FocusNode();
  ResourceKind section = ResourceKind.instances;
  ResourceLibrary? catalog;
  int catalogRequest = 0;
  bool loadingCatalog = false;
  String? catalogError;
  ResourceListState get listState => widget.resources[section];
  final scroll = ScrollController(keepScrollOffset: false);
  bool compactResource = false;
  bool get instances => section == ResourceKind.instances;
  void updateCatalog(VoidCallback change) => setState(change);

  void find() {
    setState(() {
      compactDetail = compactResource = false;
    });
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || !widget.visible) return;
      final controller = instances ? search : catalogSearch;
      searchFocus.requestFocus();
      controller.selection = TextSelection(
        baseOffset: 0,
        extentOffset: controller.text.length,
      );
    });
  }

  void switchSection(ResourceKind next) {
    if (next == section) return;
    searchFocus.unfocus();
    setState(() {
      section = next;
      widget.resources.show(next);
      compactResource = false;
      compactDetail = false;
      catalogSearch.text = listState.query;
    });
    if (!instances &&
        !loadingCatalog &&
        (catalog == null || catalogError != null)) {
      loadCatalog();
    }
  }

  Set<String>? selection;
  Map<String, InstanceLayout> layouts = {};
  String? group;
  int layoutRequest = 0;
  @override
  void initState() {
    super.initState();
    if (widget.visible) widget.resources.show(section);
    loadLayouts();
  }

  Future<void> loadLayouts() async {
    final ticket = ++layoutRequest;
    try {
      final values = await instanceLayouts(preview: _preview);
      if (!mounted || ticket != layoutRequest) return;
      setState(() {
        layouts = {for (final item in values) item.id: item};
        if (!values.any((l) => l.group == group)) group = null;
        retainVisible();
      });
    } on AnyhowException catch (error) {
      if (mounted) await widget.guard(() => Future.error(error));
    }
  }

  bool archived = false;
  _Tab tab = _Tab.settings;
  bool compactDetail = false;
  bool busy = false;

  @override
  void dispose() {
    search.dispose();
    catalogSearch.dispose();
    scroll.dispose();
    searchFocus.dispose();
    super.dispose();
  }

  @override
  void didUpdateWidget(_Library oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.visible && !oldWidget.visible) {
      section = widget.resources.section ?? section;
      if (!instances) catalogSearch.text = listState.query;
    }
    if (widget.visible && widget.resources.section == null) {
      widget.resources.show(section);
    }
    if (oldWidget.rows != widget.rows) {
      loadLayouts();
      if (instances || !widget.visible) {
        catalogRequest++;
        catalog = null;
        loadingCatalog = false;
      }
    }
    if (widget.visible &&
        !instances &&
        (!oldWidget.visible || oldWidget.rows != widget.rows)) {
      loadCatalog();
    }
    if (oldWidget.current?.id != widget.current?.id) {
      if (group != null && layouts[widget.current?.id]?.group != group) {
        group = null;
      }
      tab = _Tab.settings;
      archived = false;
      selection = null;
    } else if (oldWidget.rows != widget.rows) {
      retainVisible();
    }
  }

  Iterable<Instance> get visibleRows {
    final query = search.text.toLowerCase();
    return widget.rows.where(
      (r) =>
          r.archived == archived &&
          (group == null || (layouts[r.id]?.group ?? '') == group) &&
          (query.isEmpty ||
              '${r.name} ${_description(r)}'.toLowerCase().contains(query)),
    );
  }

  void retainVisible() {
    if (selection?.isNotEmpty == true) {
      selection!.retainAll(visibleRows.map((row) => row.id));
    }
  }

  Future<void> run(Future<void> Function() operation) async {
    if (busy) return;
    setState(() => busy = true);
    try {
      await widget.guard(operation);
    } finally {
      if (mounted) setState(() => busy = false);
    }
  }

  void update(Instance row, {String? name, int? memory, bool? pin}) =>
      run(() async {
        await updateInstance(
          id: row.id,
          name: name ?? row.name,
          memoryMb: memory ?? row.memoryMb,
          archived: row.archived,
          pinned: pin ?? row.pinned,
          preview: _preview,
        );
        await widget.onChange(row.id);
      });

  void setArchived(List<String> ids, bool value) => run(() async {
    await batchArchive(preview: _preview, ids: ids, archived: value);
    await widget.onChange(value ? null : ids.first);
    if (!mounted) return;
    setState(() {
      selection = null;
      archived = false;
      compactDetail = false;
    });
  });

  Future<void> selectCreated(Instance row) async {
    if (!mounted) return;
    await widget.onChange(row.id);
    if (!mounted) return;
    setState(() {
      section = ResourceKind.instances;
      if (widget.visible) widget.resources.show(section);
      search.clear();
      archived = false;
      compactDetail = true;
    });
  }

  void duplicate(Instance row, {required bool entire}) => run(() async {
    final copy = entire ? copyInstance : duplicateInstance;
    final created = await copy(
      id: row.id,
      name: '${row.name} ${tr('Copy', '副本')}',
      preview: _preview,
    );
    await selectCreated(created);
  });

  void importInstance() => run(() async {
    final source = await getDirectoryPath(
      confirmButtonText: tr('Choose Instance Folder', '选择实例文件夹'),
      canCreateDirectories: false,
    );
    if (source == null || !mounted) return;
    final review = await inspectLauncher(source: source);
    if (!mounted) return;
    final options = await showFloatingDialog<_ImportOptions>(
      context: context,
      dismissible: false,
      child: _LauncherReview(
        review: review,
        launcher: Directory(source).parent.parent.path,
      ),
    );
    if (options == null || !mounted) return;
    final created = await importLauncher(
      preview: _preview,
      source: source,
      name: options.name,
      reuse: options.reuse,
      fingerprint: review.fingerprint,
    );
    await selectCreated(created);
  });

  Widget sidebar() {
    final visible = visibleRows.toList(growable: false);
    final groups =
        layouts.values
            .map((item) => item.group)
            .where((g) => g.isNotEmpty)
            .toSet()
            .toList()
          ..sort();
    final selected = selection;
    final all = selected != null && selected.length == visible.length;
    final disabled = widget.locked || selected == null || selected.isEmpty;
    return Column(
      spacing: 10,
      children: [
        sectionPicker(),
        Row(
          children: [
            Expanded(
              child: SearchField(
                controller: search,
                focusNode: searchFocus,
                hintText: tr('Search', '搜索实例'),
                onChanged: (_) => setState(retainVisible),
              ),
            ),
            if (selected != null || visible.isNotEmpty)
              TextButton(
                onPressed: () => setState(
                  () => selection = selected == null ? <String>{} : null,
                ),
                child: Text(
                  selected == null ? tr('Select', '选择') : tr('Cancel', '取消'),
                ),
              ),
          ],
        ),
        PopupAnchor(
          targetBuilder: (open) => TextButton(
            onPressed: open,
            child: Row(
              spacing: 8,
              children: [
                Expanded(
                  child: Text(
                    archived
                        ? tr('Archived', '已归档')
                        : group ?? tr('All instances', '全部实例'),
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                  ),
                ),
                const GlyphIcon(Glyphs.chevronDown, size: 14),
              ],
            ),
          ),
          popupBuilder: (_) => PopupMenu(
            items: [
              for (final g in <String?>[null, ...groups])
                PopupMenuItem(
                  label: g ?? tr('All instances', '全部实例'),
                  checked: !archived && group == g,
                  onPressed: () => setState(() {
                    archived = false;
                    group = g;
                    selection = null;
                  }),
                ),
              PopupMenuItem(
                label: tr('Archived', '已归档'),
                checked: archived,
                onPressed: () => setState(() {
                  archived = true;
                  group = null;
                  selection = null;
                  compactDetail = false;
                }),
              ),
            ],
          ),
        ),
        Expanded(
          child: visible.isEmpty
              ? Center(
                  child: Text(
                    search.text.isNotEmpty
                        ? tr('No matches', '没有匹配的实例')
                        : archived
                        ? tr('No archived instances', '没有已归档的实例')
                        : tr('No instances', '还没有实例'),
                  ),
                )
              : ListView.builder(
                  key: const PageStorageKey(ResourceKind.instances),
                  itemCount: visible.length,
                  itemBuilder: (context, i) {
                    final row = visible[i];
                    final checked =
                        selected?.contains(row.id) ??
                        (!archived && widget.current?.id == row.id);
                    void choose() {
                      if (selected == null) {
                        widget.onSelect(row);
                        setState(() => compactDetail = true);
                      } else {
                        setState(() {
                          if (checked) {
                            selected.remove(row.id);
                          } else {
                            selected.add(row.id);
                          }
                        });
                      }
                    }

                    final inert = archived && selected == null;
                    return Padding(
                      key: ValueKey((row.id, inert)),
                      padding: const EdgeInsets.only(bottom: 6),
                      child: Card(
                        isSelected: checked,
                        inert: inert,
                        fill: checked
                            ? context.colorScheme.primary.withValues(alpha: .16)
                            : null,
                        onPressed: inert ? null : choose,
                        child: ListRow(
                          leading: InstanceIcon(
                            layouts[row.id]?.icon ?? 'grass',
                          ),
                          title: Text(
                            row.name,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                          ),
                          subtitle: Text(_description(row)),
                          trailing: selected != null
                              ? ExcludeFocus(
                                  child: Checkbox(
                                    value: checked,
                                    onChanged: (_) => choose(),
                                  ),
                                )
                              : archived
                              ? TextButton(
                                  key: ValueKey(widget.locked),
                                  onPressed: widget.locked
                                      ? null
                                      : () => setArchived([row.id], false),
                                  child: Text(tr('Restore', '恢复')),
                                )
                              : row.pinned
                              ? Text(tr('Pinned', '已固定'))
                              : null,
                        ),
                      ),
                    );
                  },
                ),
        ),
        if (selected == null)
          _AddActions(add: widget.onAdd, importFolder: importInstance)
        else
          Wrap(
            alignment: WrapAlignment.center,
            spacing: 8,
            runSpacing: 6,
            children: [
              if (visible.isNotEmpty)
                TextButton(
                  onPressed: () => setState(() {
                    if (all) {
                      selected.clear();
                    } else {
                      selected.addAll(visible.map((row) => row.id));
                    }
                  }),
                  child: Text(
                    all
                        ? tr('Deselect All', '取消全选')
                        : tr('Select Visible', '选择可见项'),
                  ),
                ),
              TextButton(
                key: ValueKey(('group', disabled)),
                onPressed: disabled
                    ? null
                    : () => assignGroup(selected.toList()),
                child: Text(tr('Group…', '分组…')),
              ),
              FilledButton(
                key: ValueKey(disabled),
                onPressed: disabled
                    ? null
                    : () => setArchived(
                        selected.toList(growable: false),
                        !archived,
                      ),
                child: Text(
                  '${archived ? tr('Restore', '恢复') : tr('Archive', '归档')} (${selected.length})',
                ),
              ),
            ],
          ),
      ],
    );
  }

  Future<void> assignGroup(List<String> ids) async {
    final value = await showFloatingDialog<String>(
      context: context,
      child: const _GroupDialog(),
    );
    if (!mounted || value == null) return;
    await run(() async {
      await groupInstances(preview: _preview, ids: ids, group: value);
      if (!mounted) return;
      setState(() {
        selection = null;
        group = null;
      });
      await loadLayouts();
    });
  }

  void showDetail() {
    setState(() {
      section = ResourceKind.instances;
      archived = false;
      selection = null;
      compactDetail = true;
    });
  }

  Widget transition(Instance row, bool compact, {bool narrow = false}) {
    final child = KeyedSubtree(
      key: ValueKey(row.id),
      child: detail(row, compact, narrow: narrow),
    );
    return child;
  }

  Future<void> joinServer(Instance row) async {
    var input = '';
    final address = await showFloatingDialog<String>(
      context: context,
      child: StatefulBuilder(
        builder: (context, setState) {
          final error = _serverError(input.trim());
          void submit() {
            final value = input.trim();
            if (_serverError(value) == null &&
                ModalRoute.isCurrentOf(context) == true) {
              Navigator.pop(context, value);
            }
          }

          return AlertDialog(
            title: tr('Join Server', '加入服务器'),
            hasFields: true,
            actions: [
              TextButton(
                onPressed: () => Navigator.pop(context),
                child: Text(tr('Cancel', '取消')),
              ),
              TextButton(
                key: ValueKey(error == null),
                onPressed: error == null ? submit : null,
                child: Text(tr('Join', '加入')),
              ),
            ],
            child: Semantics(
              label: tr('Server address', '服务器地址'),
              child: TextFormField(
                autofocus: true,
                decoration: InputDecoration(
                  hintText: tr('Host[:port]', '主机[:端口]'),
                  errorText: input.isEmpty ? null : error,
                ),
                onChanged: (text) => setState(() => input = text),
                onEditingComplete: submit,
              ),
            ),
          );
        },
      ),
    );
    if (address != null && mounted && widget.signedIn && !widget.locked) {
      widget.onPlay(row, server: address);
    }
  }

  Widget detail(Instance row, bool compact, {bool narrow = false}) {
    final mode = widget.signedIn ? _LaunchMode.offline : _LaunchMode.demo;
    final actions = [
      if (widget.signedIn)
        TextButton(
          key: ValueKey(('join', widget.locked)),
          onPressed: widget.locked ? null : () => joinServer(row),
          child: Text(tr('Join Server…', '加入服务器…')),
        ),
      TextButton(
        key: ValueKey((mode, widget.locked)),
        onPressed: widget.locked ? null : () => widget.onPlay(row, mode: mode),
        child: Text(
          widget.signedIn ? tr('Play Offline', '离线启动') : tr('Play Demo', '试玩'),
        ),
      ),
      FilledButton(
        key: ValueKey(widget.locked),
        onPressed: widget.locked ? null : () => widget.onPlay(row),
        child: Text(widget.signedIn ? tr('Play', '启动游戏') : tr('Sign in', '登录')),
      ),
    ];
    return Column(
      spacing: 12,
      children: [
        Row(
          spacing: 8,
          children: [
            if (compact)
              TextButton(
                onPressed: () => setState(() => compactDetail = false),
                child: Text(tr('Back', '返回')),
              ),
            if (!narrow)
              Semantics(
                button: true,
                child: Tooltip(
                  message: tr('Show on Home', '在首页显示'),
                  child: PressRegion(
                    onTap: () => widget.onHome(row),
                    child: ClipRRect(
                      borderRadius: BorderRadius.circular(7),
                      child: SizedBox(
                        width: 56,
                        height: 42,
                        child: InstanceArt(row: row),
                      ),
                    ),
                  ),
                ),
              ),
            if (narrow)
              TextButton(
                onPressed: () => widget.onHome(row),
                child: Text(tr('Home', '首页')),
              ),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    row.name,
                    style: const TextStyle(
                      fontWeight: FontWeight.bold,
                      fontSize: 20,
                    ),
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                  ),
                  Text(_description(row)),
                ],
              ),
            ),
            if (!narrow) ...actions,
          ],
        ),
        if (narrow) Wrap(spacing: 8, children: actions),
        SegmentedControl<_Tab>(
          segments: [
            (_Tab.settings, tr('Settings', '设置')),
            if (row.supportsMods) (_Tab.mods, tr('Mods', '模组')),
            (_Tab.packs, tr('Packs', '资源')),
            (_Tab.worlds, tr('Worlds', '存档')),
            (_Tab.logs, tr('Logs', '日志')),
          ],
          value: tab,
          onChanged: (t) => setState(() => tab = t),
        ),
        Expanded(
          child: IndexedStack(
            index: tab.index,
            children: [
              _Editor(
                key: ValueKey(('editor', row.id)),
                row: row,
                locked: widget.locked,
                guard: widget.guard,
                onSave: (name, memory) =>
                    update(row, name: name, memory: memory),
                onCover: () => widget.onHome(row),
                onDevelop: () => widget.onDevelop(row),
                onPin: () => update(row, pin: !row.pinned),
                onCopySettings: () => duplicate(row, entire: false),
                onDuplicate: () => duplicate(row, entire: true),
                onArchive: () => setArchived([row.id], true),
                verify: () => widget.onPlay(row, mode: _LaunchMode.verify),
                refresh: widget.onChange,
              ),
              if (row.supportsMods)
                ModsPanel(
                  key: ValueKey(('mods', row.id, widget.modRevision)),
                  visible: widget.visible && tab == _Tab.mods,
                  instance: row,
                  preview: _preview,
                  locked: widget.locked,
                )
              else
                const SizedBox.shrink(),
              if (tab == _Tab.logs)
                _Logs(
                  key: ValueKey(row.id),
                  row: row,
                  locked: widget.locked,
                  onRepaired: widget.onRepaired,
                )
              else
                const SizedBox.shrink(),
              if (tab == _Tab.worlds)
                _Worlds(
                  key: ValueKey(('worlds', row.id)),
                  row: row,
                  rows: widget.rows,
                  locked: widget.locked,
                )
              else
                const SizedBox.shrink(),
              if (tab == _Tab.packs)
                _Packs(key: ValueKey(row.id), row: row, locked: widget.locked)
              else
                const SizedBox.shrink(),
            ],
          ),
        ),
      ],
    );
  }

  Widget layout(BuildContext context, BoxConstraints size) {
    if (!instances) return resourceLayout(size.maxWidth < 720);
    final row = widget.current;
    if (size.maxWidth < 720) {
      return compactDetail && row != null && !archived && selection == null
          ? transition(
              row,
              true,
              narrow: size.maxWidth < (widget.signedIn ? 560 : 420),
            )
          : sidebar();
    }
    return Row(
      spacing: 20,
      children: [
        SizedBox(width: 250, child: sidebar()),
        Expanded(
          child: row == null || archived
              ? const SizedBox.shrink()
              : ExcludeFocus(
                  excluding: selection != null,
                  child: Offstage(
                    offstage: selection != null,
                    child: transition(
                      row,
                      false,
                      narrow: widget.signedIn && size.maxWidth < 830,
                    ),
                  ),
                ),
        ),
      ],
    );
  }

  @override
  Widget build(BuildContext context) => Stack(
    fit: StackFit.expand,
    children: [
      ExcludeFocus(
        excluding: busy,
        child: AbsorbPointer(
          absorbing: busy,
          child: Padding(
            padding: const EdgeInsets.fromLTRB(20, 8, 20, 16),
            child: LayoutBuilder(builder: layout),
          ),
        ),
      ),
      if (busy)
        Positioned(
          top: 0,
          left: 0,
          right: 0,
          child: Semantics(
            liveRegion: true,
            label: tr('Working…', '正在处理…'),
            child: const LinearProgressIndicator(),
          ),
        ),
    ],
  );
}

final _serverParts = RegExp(r'^(?:\[([0-9a-fA-F:.]+)\]|([^:]+))(?::([^:]*))?$');
final _dnsLabel = RegExp(r'^[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?$');
final _numericHost = RegExp(r'^[0-9.]+$');

String? _serverError(String address) {
  final parts = _serverParts.firstMatch(address);
  final ipv6 = parts?[1];
  final host = parts?[2];
  final valid = ipv6 != null
      ? InternetAddress.tryParse(ipv6)?.type == InternetAddressType.IPv6
      : host != null &&
            host.length <= 253 &&
            (_numericHost.hasMatch(host)
                ? InternetAddress.tryParse(host)?.type ==
                      InternetAddressType.IPv4
                : host.split('.').every(_dnsLabel.hasMatch));
  if (!valid) {
    return tr('Enter a host or [IPv6] address.', '请输入主机名、IPv4 或 [IPv6] 地址。');
  }
  final port = parts?[3];
  if (port != null &&
      (port.length > 5 || _ClientSettings._number(port, 1, 65535) == null)) {
    return tr('Enter a port from 1 to 65535.', '请输入 1 到 65535 之间的端口号。');
  }
  return null;
}

typedef _ImportOptions = ({String name, bool reuse});

class _LauncherReview extends StatefulWidget {
  const _LauncherReview({required this.review, required this.launcher});
  final MigrationReview review;
  final String launcher;

  @override
  State<_LauncherReview> createState() => _LauncherReviewState();
}

class _LauncherReviewState extends State<_LauncherReview> {
  late final name = TextEditingController(text: widget.review.name);
  bool reuse = false;

  @override
  void dispose() {
    name.dispose();
    super.dispose();
  }

  String fileSize(int bytes) {
    if (bytes < 1024) return '$bytes B';
    const units = ['KiB', 'MiB', 'GiB', 'TiB'];
    var size = bytes / 1024;
    var unit = 0;
    while (size >= 1024 && unit < units.length - 1) {
      size /= 1024;
      unit++;
    }
    return '${size.toStringAsFixed(1)} ${units[unit]}';
  }

  @override
  Widget build(BuildContext context) {
    final review = widget.review;
    final files = tr(
      review.files == 1 ? '1 file' : '${review.files} files',
      '${review.files} 个文件',
    );
    final loader = review.loader.isEmpty ? tr('unknown', '未知') : review.loader;
    final label = tr('Instance name', '实例名称');
    final instanceName = name.text.trim();
    void toggle() => setState(() => reuse = !reuse);
    return AlertDialog(
      title: tr('Import Instance', '导入实例'),
      hasFields: true,
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: Text(tr('Cancel', '取消')),
        ),
        TextButton(
          key: ValueKey(instanceName.isEmpty),
          onPressed: instanceName.isEmpty
              ? null
              : () => Navigator.pop<_ImportOptions>(context, (
                  name: instanceName,
                  reuse: reuse,
                )),
          child: Text(tr('Import', '导入')),
        ),
      ],
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        spacing: 12,
        children: [
          Semantics(
            label: label,
            child: TextField(
              controller: name,
              decoration: InputDecoration(hintText: label),
              onChanged: (_) => setState(() {}),
            ),
          ),
          Text(
            review.fabric
                ? 'Minecraft ${review.version} (Fabric $loader)'
                : 'Minecraft ${review.version}',
          ),
          Text('$files (${fileSize(review.bytes)})'),
          MergeSemantics(
            child: PressRegion(
              onTap: toggle,
              shape: AppShape.all(AppCorner.sm),
              child: Row(
                children: [
                  ExcludeFocus(
                    child: Checkbox(value: reuse, onChanged: (_) => toggle()),
                  ),
                  Expanded(
                    child: Text(
                      tr(
                        'Reuse shared resources from ${widget.launcher}',
                        '复用 ${widget.launcher} 中的共享资源',
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ),
          Text(
            tr(
              'Close the game before importing. Only import from a trusted source.',
              '导入前请关闭游戏。请只导入来源可信的实例。',
            ),
          ),
        ],
      ),
    );
  }
}

class _Editor extends StatefulWidget {
  const _Editor({
    super.key,
    required this.row,
    required this.locked,
    required this.onSave,
    required this.onCover,
    required this.onDevelop,
    required this.onPin,
    required this.onCopySettings,
    required this.onDuplicate,
    required this.onArchive,
    required this.verify,
    required this.refresh,
    required this.guard,
  });
  final Instance row;
  final bool locked;
  final void Function(String, int) onSave;
  final VoidCallback onDevelop;
  final VoidCallback onCover,
      onPin,
      onCopySettings,
      onDuplicate,
      onArchive,
      verify;
  final Future<void> Function([String?]) refresh;
  final _Guard guard;
  @override
  State<_Editor> createState() => _EditorState();
}

class _EditorState extends State<_Editor> {
  late final name = TextEditingController(text: widget.row.name);
  late double memory = widget.row.memoryMb.toDouble();
  @override
  void dispose() {
    name.dispose();
    super.dispose();
  }

  void cover(bool clear) => widget.guard(() async {
    final row = widget.row;
    final file = clear
        ? null
        : await openFile(
            acceptedTypeGroups: [
              XTypeGroup(
                label: tr('Cover image', '封面图片'),
                extensions: const ['jpg', 'jpeg', 'png', 'webp'],
              ),
            ],
          );
    if (!clear && file == null) return;
    await applyCover(row, file?.path);
  });
  Future<void> applyCover(Instance row, String? path) async {
    await setCover(preview: _preview, id: row.id, path: path);
    if (row.coverPath != null) await FileImage(File(row.coverPath!)).evict();
    await widget.refresh();
  }

  @override
  Widget build(BuildContext context) {
    final row = widget.row;
    final locked = widget.locked;
    final dirty =
        name.text.trim().isNotEmpty &&
        (name.text.trim() != row.name || memory != row.memoryMb);
    Widget group(List<Widget> rows) => DecoratedBox(
      decoration: BoxDecoration(
        color: SurfaceLevel.card.colorOf(context.colorScheme),
        borderRadius: BorderRadius.circular(16),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: rows,
      ),
    );
    return Align(
      alignment: Alignment.topCenter,
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 560),
        child: ListView(
          padding: const EdgeInsets.only(bottom: 12),
          children: [
            group([
              Padding(
                padding: const EdgeInsets.fromLTRB(16, 12, 16, 4),
                child: Row(
                  spacing: 12,
                  children: [
                    Expanded(
                      child: FilledInputTheme(
                        fillColor: context.colorScheme.surfaceContainerHighest,
                        child: TextField(
                          controller: name,
                          decoration: InputDecoration(
                            hintText: tr('Instance name', '实例名称'),
                          ),
                          onChanged: (_) => setState(() {}),
                        ),
                      ),
                    ),
                    FilledButton(
                      key: ValueKey(locked || !dirty),
                      onPressed: locked || !dirty
                          ? null
                          : () =>
                                widget.onSave(name.text.trim(), memory.round()),
                      child: Text(tr('Save', '保存')),
                    ),
                  ],
                ),
              ),
              Padding(
                padding: const EdgeInsets.fromLTRB(16, 8, 16, 6),
                child: _MemorySlider(
                  title: tr('Maximum memory', '最大内存'),
                  value: memory,
                  onChanged: (v) => setState(() => memory = v),
                ),
              ),
            ]),
            const SizedBox(height: 12),
            group([
              ListRow(
                title: Text(tr('Pin to Home', '固定到首页')),
                trailing: Switch(
                  key: ValueKey(locked),
                  value: row.pinned,
                  onChanged: locked ? null : (_) => widget.onPin(),
                ),
              ),
              ListRow(
                title: Text(tr('Cover', '封面')),
                trailing: Row(
                  mainAxisSize: MainAxisSize.min,
                  spacing: 8,
                  children: [
                    if (row.coverPath != null)
                      TextButton(
                        onPressed: () => cover(true),
                        child: Text(tr('Reset', '重置')),
                      ),
                    TextButton(
                      onPressed: () => cover(false),
                      child: Text(tr('Choose Image…', '选取图片…')),
                    ),
                  ],
                ),
              ),
              ListRow(
                title: Text(tr('Game files', '游戏文件')),
                trailing: TextButton(
                  key: ValueKey(locked),
                  onPressed: locked ? null : widget.verify,
                  child: Text(tr('Install or Repair', '安装或修复')),
                ),
              ),
            ]),
            const SizedBox(height: 12),
            Row(
              spacing: 8,
              children: [
                for (final screenshots in [false, true])
                  Expanded(
                    child: TextButton(
                      onPressed: () => widget.guard(() async {
                        if (!screenshots) {
                          await openFolder(
                            preview: _preview,
                            id: row.id,
                            screenshots: false,
                          );
                          return;
                        }
                        await showFloatingDialog<void>(
                          context: context,
                          child: _Gallery(
                            row: row,
                            onCover: (path) async {
                              await applyCover(row, path);
                              if (mounted) widget.onCover();
                            },
                          ),
                        );
                      }),
                      child: Text(
                        screenshots
                            ? tr('Screenshots', '游戏截图')
                            : tr('Open Folder', '打开文件夹'),
                      ),
                    ),
                  ),
                PopupAnchor(
                  targetBuilder: (open) => TextButton(
                    onPressed: locked ? null : open,
                    child: Text(tr('More', '更多')),
                  ),
                  popupBuilder: (_) => PopupMenu(
                    items: [
                      PopupMenuItem(
                        label: tr('Copy Settings', '仅复制设置'),
                        onPressed: widget.onCopySettings,
                      ),
                      PopupMenuItem(
                        label: tr('Duplicate Instance', '完整复制实例'),
                        onPressed: widget.onDuplicate,
                      ),
                      PopupMenuItem(
                        label: tr('Start Developer Session…', '启动开发会话…'),
                        onPressed: widget.onDevelop,
                      ),
                      PopupMenuItem(
                        label: tr('Archive Instance', '归档实例'),
                        onPressed: widget.onArchive,
                      ),
                    ],
                  ),
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}
