part of 'main.dart';

String _description(Instance row) => row.loader == 'Vanilla'
    ? 'Minecraft ${row.version}'
    : '${row.version} (${row.loaderLabel})';

enum _SourceAction { create, pack }

class _AddActions extends StatelessWidget {
  const _AddActions({
    required this.add,
    required this.importFolder,
    this.addGroup,
  });
  final VoidCallback? addGroup;
  final ValueChanged<_SourceAction> add;
  final VoidCallback importFolder;

  @override
  Widget build(BuildContext context) {
    final floating = addGroup != null;
    Widget tool(String label, Glyph icon, VoidCallback onPressed) => Tooltip(
      message: label,
      child: ChoiceSurface(
        shape: AppShape.full,
        fill: Colors.transparent,
        onPressed: onPressed,
        child: SizedBox.square(
          dimension: 40,
          child: Center(child: GlyphIcon(icon, size: 20)),
        ),
      ),
    );
    final create = floating
        ? FilledButton.icon(
            onPressed: () => add(_SourceAction.create),
            icon: const GlyphIcon(Tabler.plus, size: 16),
            label: Text(t.common.newInstance),
          )
        : FilledButton(
            onPressed: () => add(_SourceAction.create),
            child: Text(t.common.newInstance, maxLines: 1, softWrap: false),
          );
    Widget menu(BuildContext context) => PopupMenu(
      items: [
        PopupMenuItem(
          label: t.library.chooseModpack,
          onPressed: () => add(_SourceAction.pack),
        ),
        PopupMenuItem(
          label: t.library.importInstanceFolder,
          onPressed: importFolder,
        ),
      ],
    );
    final importMenu = Builder(
      builder: (anchor) {
        void open() => _openMenu(anchor, t.library.importAction, menu);
        if (floating) {
          return tool(t.library.importAction, Tabler.downloadFilled, open);
        }
        return TextButton(
          onPressed: open,
          child: Row(
            mainAxisSize: MainAxisSize.min,
            spacing: 4,
            children: [
              Text(t.library.importAction),
              const GlyphIcon(Tabler.chevronDown, size: 14),
            ],
          ),
        );
      },
    );
    return Row(
      mainAxisSize: floating ? MainAxisSize.min : MainAxisSize.max,
      spacing: 8,
      children: floating
          ? [
              tool(t.library.addGroup, Tabler.stack2Filled, addGroup!),
              importMenu,
              create,
            ]
          : [Expanded(child: create), importMenu],
    );
  }
}

class _GroupDialog extends StatefulWidget {
  const _GroupDialog(this.groups);
  final Iterable<String> groups;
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
    title: t.library.moveToGroup,
    actions: [
      TextButton(
        onPressed: () => Navigator.pop(context),
        child: Text(t.common.cancel),
      ),
      TextButton(onPressed: save, child: Text(t.common.save)),
    ],
    child: SizedBox(
      width: 420,
      child: GroupCombo(
        controller: controller,
        autofocus: true,
        groups: widget.groups,
        onSubmit: save,
        hint: t.library.leaveEmptyToUngroup,
      ),
    ),
  );
}

typedef _Guard = Future<void> Function(Future<void> Function());

class _Library extends StatefulWidget {
  const _Library({
    super.key,
    required this.search,
    required this.rows,
    required this.modRevision,
    required this.visible,
    required this.submit,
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
    required this.onAdd,
    required this.guard,
  });
  final List<Instance> rows;
  final _LibrarySearch search;
  final int modRevision;
  final bool visible;
  final void Function(ModInstall, Rect) submit;
  final Instance? current;
  final List<Profile> profiles;
  Profile? get account => profiles.where((p) => p.selected).firstOrNull;
  bool get signedIn => account != null;
  final ResourceLibraryState resources;
  final VoidCallback onAccounts;
  final ValueChanged<String> notify;
  final bool locked;
  final ValueChanged<Instance> onSelect, onHome;
  final Future<void> Function([String?]) onChange;
  final void Function(
    Instance, {
    LaunchMode mode,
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

enum _Tab { settings, mods, logs, worlds, packs, photos }

class _LibraryState extends State<_Library> {
  TextEditingController get search => widget.search.controller;
  FocusNode get searchFocus => widget.search.focus;
  bool grid = true;
  ResourceKind section = ResourceKind.instances;
  ResourceLibrary? catalog;
  int catalogRequest = 0;
  bool loadingCatalog = false;
  String? catalogError;
  ResourceListState get listState => widget.resources[section];
  final worldScroll = ScrollController(keepScrollOffset: false);
  final serverScroll = ScrollController(keepScrollOffset: false);
  ScrollController get scroll => worlds ? worldScroll : serverScroll;
  final instanceScroll = ScrollController();
  final archiveScroll = ScrollController();

  void rememberSource() {
    if (!instances) return;
    listState.query = search.text;
    listState.selection.clear();
    if (widget.current case final selected?) {
      listState.selection.add(selected.id);
    }
    if (widget.current case final selected? when instanceScroll.hasClients) {
      listState.anchor = (id: selected.id, offset: instanceScroll.offset);
    }
  }

  FocusNode? pointerOrigin;

  FocusNode? get sourceFocus {
    final node = pointerOrigin ?? FocusManager.instance.primaryFocus;
    return node == searchFocus ||
            node?.context?.findAncestorStateOfType<_LibraryState>() == this
        ? node
        : null;
  }

  bool focusSource(FocusNode? previous) {
    if (!widget.visible) return false;
    if (previous?.context?.mounted == true &&
        previous!.canRequestFocus &&
        previous.context!.findAncestorStateOfType<_LibraryState>() == this) {
      previous.requestFocus();
      return true;
    }
    if (searchFocus.context == null ||
        !searchFocus.canRequestFocus ||
        previous == null) {
      return false;
    }
    searchFocus.requestFocus();
    return true;
  }

  bool compactResource = false;
  bool get instances => section == ResourceKind.instances;
  void updateCatalog(VoidCallback change) => setState(change);

  void find() {
    if (workspace == _Tab.logs && logViewer.currentState?.log != null) {
      logViewer.currentState!.find();
      return;
    }
    if (workspace != null) showWorkspace(null);
    if (!instances) setState(() => compactResource = false);
    widget.search.open();
  }

  void dismiss() {
    if (widget.search.expanded) {
      widget.search.close();
    } else if (selection != null) {
      setState(() => selection = null);
    } else if (workspace != null) {
      showWorkspace(null);
    } else if (instances && inspectorOpen) {
      setState(() => inspectorOpen = false);
    } else if (compactResource) {
      setState(() => compactResource = false);
    }
  }

  void queryChanged() {
    if (search.text == listState.query) return;
    setState(() {
      listState.query = search.text;
      listState.anchor = null;
      if (instances) {
        retainVisible();
      } else {
        compactResource = false;
      }
    });
    final controller = !instances
        ? scroll
        : archived
        ? archiveScroll
        : instanceScroll;
    if (controller.hasClients) controller.jumpTo(0);
  }

  void switchSection(ResourceKind next) {
    if (next == section) return;
    searchFocus.unfocus();
    setState(() {
      section = next;
      widget.search.select(next);
      widget.resources.show(next);
      compactResource = false;
      inspectorOpen = false;
      selection = null;
      search.text = listState.query;
    });
    if (!instances &&
        !loadingCatalog &&
        (catalog == null || catalogError != null)) {
      loadCatalog();
    }
  }

  Set<String>? selection;
  Map<String, InstanceLayout> layouts = {};
  Set<String> groupNames = {};
  int layoutRequest = 0;
  @override
  void initState() {
    super.initState();
    if (widget.visible) widget.resources.show(section);
    search.addListener(queryChanged);
    loadLayouts();
  }

  Future<void> loadLayouts() async {
    final ticket = ++layoutRequest;
    try {
      final values = await instanceLayouts(preview: _preview);
      final groups = await instanceGroups(preview: _preview);
      if (!mounted || ticket != layoutRequest) return;
      setState(() {
        layouts = {for (final item in values) item.id: item};
        groupNames = groups.toSet();
        retainVisible();
      });
    } on Object catch (error) {
      if (!_isBridgeError(error)) rethrow;
      if (mounted && ticket == layoutRequest) {
        await widget.guard(() => Future.error(error));
      }
    }
  }

  bool archived = false;
  bool archiveMerged = false;
  _Tab tab = _Tab.settings;
  bool _inspectorOpen = false;
  bool get inspectorOpen => _inspectorOpen;
  set inspectorOpen(bool value) {
    _inspectorOpen = value;
    if (!value) workspace = null;
  }

  _Tab? workspace;
  int summaryRevision = 0;
  final logViewer = GlobalKey<_LogsState>();

  void showWorkspace(_Tab? page) {
    if (page == workspace) return;
    searchFocus.unfocus();
    setState(() {
      if (workspace != null) summaryRevision++;
      workspace = page;
    });
  }

  bool busy = false;

  @override
  void dispose() {
    search.removeListener(queryChanged);
    worldScroll.dispose();
    serverScroll.dispose();
    instanceScroll.dispose();
    archiveScroll.dispose();
    super.dispose();
  }

  @override
  void didUpdateWidget(_Library oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.visible && !oldWidget.visible) {
      section = widget.resources.section ?? section;
      if (search.text != listState.query || widget.search._section != section) {
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (mounted && widget.visible) {
            widget.search.select(section);
            search.text = listState.query;
          }
        });
      }
      if (instances && listState.selection.isNotEmpty) {
        final anchor = listState.anchor;
        if (anchor != null) {
          WidgetsBinding.instance.addPostFrameCallback((_) {
            if (!mounted ||
                !widget.visible ||
                !instances ||
                !instanceScroll.hasClients) {
              return;
            }
            final position = instanceScroll.position;
            instanceScroll.jumpTo(
              anchor.offset.clamp(0.0, position.maxScrollExtent),
            );
          });
        }
      }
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
      workspace = null;
      if (widget.current == null) inspectorOpen = false;
      tab = _Tab.settings;
      archived = false;
      selection = null;
    } else if (oldWidget.rows != widget.rows) {
      retainVisible();
    }
  }

  Iterable<Instance> get visibleRows {
    final query = search.text.trim().toLowerCase();
    return widget.rows.where(
      (row) =>
          row.archived == archived &&
          (query.isEmpty ||
              '${row.name} ${_description(row)} ${layouts[row.id]?.group ?? ''}'
                  .toLowerCase()
                  .contains(query)),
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
        await pendingWrites.run(
          () => updateInstance(
            id: row.id,
            name: name ?? row.name,
            memoryMb: memory ?? row.memoryMb,
            archived: row.archived,
            pinned: pin ?? row.pinned,
            preview: _preview,
          ),
        );
        await widget.onChange(row.id);
      });

  void toggleArchive() {
    setState(() {
      selection = null;
      inspectorOpen = false;
      archived = !archived;
    });
    if (!archived || archiveMerged) return;
    run(() async {
      final result = await pendingWrites.run(
        () => mergeInstanceArchive(preview: _preview),
      );
      if (!mounted) return;
      if (result.changed) await widget.onChange();
      if (result.blocked.isNotEmpty) {
        throw t.library.archiveBlocked(
          names: result.blocked.join(t.common.listSeparator),
        );
      }
      archiveMerged = true;
    });
  }

  void setArchived(List<String> ids, bool value) => run(() async {
    await pendingWrites.run(
      () => batchArchive(preview: _preview, ids: ids, archived: value),
    );
    await widget.onChange(value ? null : ids.first);
    if (!mounted) return;
    setState(() {
      selection = null;
      archived = false;
      inspectorOpen = false;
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
      inspectorOpen = true;
    });
  }

  void duplicate(Instance row, {required bool entire}) => run(() async {
    final copy = entire ? copyInstance : duplicateInstance;
    final created = await pendingWrites.run(
      () => copy(
        id: row.id,
        name: '${row.name} ${t.library.copySuffix}',
        preview: _preview,
      ),
    );
    await selectCreated(created);
  });

  void importInstance() => run(() async {
    final source = await getDirectoryPath(
      confirmButtonText: t.library.chooseInstanceFolder,
      canCreateDirectories: false,
    );
    if (source == null || !mounted) return;
    final created = await importLauncherFolder(context, source);
    if (created != null) await selectCreated(created);
  });

  void chooseInstance(Instance row) {
    if (selection case final selected?) {
      setState(() {
        if (!selected.remove(row.id)) selected.add(row.id);
      });
      return;
    }
    widget.onSelect(row);
    setState(() => inspectorOpen = true);
  }

  Widget batchActions(List<Instance> visible, Set<String> selected) {
    final all = selected.length == visible.length;
    final disabled = widget.locked || selected.isEmpty;
    return Wrap(
      alignment: WrapAlignment.end,
      spacing: 6,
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
            child: Text(all ? t.library.deselectAll : t.library.selectVisible),
          ),
        TextButton(
          key: ValueKey(('group', disabled)),
          onPressed: disabled ? null : () => assignGroup(selected.toList()),
          child: Text(t.library.groupSelection),
        ),
        FilledButton(
          key: ValueKey(disabled),
          style: archived ? null : _destructiveStyle(context),
          onPressed: disabled
              ? null
              : () => setArchived(selected.toList(), !archived),
          child: Text(
            '${archived ? t.common.restore : t.library.archive} (${selected.length})',
          ),
        ),
      ],
    );
  }

  Future<void> assignGroup(List<String> ids) async {
    final value = await showAppDialog<String>(
      context: context,
      child: _GroupDialog(groupNames),
    );
    if (!mounted || value == null) return;
    await moveToGroup(ids, value);
  }

  Future<void> editGroup({String? previous, String? name}) async {
    if (widget.locked || busy) return;
    await run(() async {
      await pendingWrites.run(
        () => editInstanceGroup(
          preview: _preview,
          previous: previous,
          name: name,
        ),
      );
      if (!mounted) return;
      if (name != null &&
          !name.toLowerCase().contains(search.text.trim().toLowerCase())) {
        search.clear();
      }
      await loadLayouts();
    });
  }

  Future<void> moveToGroup(List<String> ids, String value) async {
    if (widget.locked || busy) return;
    await run(() async {
      await pendingWrites.run(
        () => groupInstances(preview: _preview, ids: ids, group: value),
      );
      if (!mounted) return;
      setState(() => selection = null);
      await loadLayouts();
    });
  }

  void showDetail() {
    setState(() {
      section = ResourceKind.instances;
      archived = false;
      selection = null;
      inspectorOpen = true;
      widget.resources.show(section);
      search.clear();
    });
  }

  Future<void> joinServer(Instance row) async {
    var input = '';
    final address = await showAppDialog<String>(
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
            title: t.library.joinServer,
            hasFields: true,
            actions: [
              TextButton(
                onPressed: () => Navigator.pop(context),
                child: Text(t.common.cancel),
              ),
              TextButton(
                key: ValueKey(error == null),
                onPressed: error == null ? submit : null,
                child: Text(t.common.join),
              ),
            ],
            child: Semantics(
              label: t.library.serverAddress,
              child: TextFormField(
                autofocus: true,
                decoration: InputDecoration(
                  hintText: t.library.hostAndPort,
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

  Widget layout(BuildContext context, BoxConstraints size) {
    if (!instances) return resourceLayout(size.maxWidth < 720);
    final visible = visibleRows.toList(growable: false);
    final query = search.text.trim().toLowerCase();
    final names = archived
        ? const <String>{}
        : query.isEmpty
        ? groupNames
        : groupNames
              .where((name) => name.toLowerCase().contains(query))
              .toSet();
    final selected = selection;
    final row = widget.current;
    final open = inspectorOpen && row != null && selected == null && !archived;
    return _LibraryCanvas(
      section: section,
      archived: archived,
      workspace: open && workspace != null
          ? workspacePage(row, workspace!)
          : null,
      inspector: open
          ? KeyedSubtree(
              key: ValueKey(row.id),
              child: inspectorContent(
                row,
                () => setState(() => inspectorOpen = false),
              ),
            )
          : null,
      controls: _LibraryToolbar.instances(
        sections: sectionPicker(),
        grid: grid,
        toggleGrid: () => setState(() => grid = !grid),
        archived: archived,
        toggleArchive: toggleArchive,
        selecting: selected != null,
        toggleSelect: visible.isEmpty && selected == null
            ? null
            : () => setState(() {
                inspectorOpen = false;
                selection = selected == null ? <String>{} : null;
              }),
      ),
      actions: selected != null
          ? batchActions(visible, selected)
          : archived
          ? null
          : _AddActions(
              add: widget.onAdd,
              importFolder: importInstance,
              addGroup: addGroup,
            ),
      child: visible.isEmpty && names.isEmpty
          ? EmptyState(
              search.text.isNotEmpty
                  ? t.library.noMatchingInstances
                  : archived
                  ? t.library.noArchivedInstances
                  : t.common.noInstances,
              icon: search.text.isNotEmpty ? Tabler.search : Tabler.layoutGrid,
            )
          : _InstanceGroups(
              rows: visible,
              names: names,
              onGroupMenu: groupMenu,
              onInstanceMenu: instanceMenu,
              layouts: layouts,
              controller: archived ? archiveScroll : instanceScroll,
              grid: grid,
              archived: archived,
              locked: widget.locked || busy,
              currentId: open ? row.id : null,
              selection: selected,
              onChoose: chooseInstance,
              onRestore: (row) => setArchived([row.id], false),
              onMove: (row, target) => moveToGroup([row.id], target),
            ),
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
          child: Listener(
            onPointerDown: (_) =>
                pointerOrigin = FocusManager.instance.primaryFocus,
            onPointerCancel: (_) => pointerOrigin = null,
            onPointerUp: (_) => scheduleMicrotask(() => pointerOrigin = null),
            child: Padding(
              padding: const EdgeInsets.fromLTRB(16, 8, 16, 0),
              child: LayoutBuilder(builder: layout),
            ),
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
            label: t.library.working,
            child: TickerMode(
              enabled: !context.disableAnimations && !Motion.fadesOnly(context),
              child: const LinearProgressIndicator(),
            ),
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
    return t.library.invalidHost;
  }
  final port = parts?[3];
  if (port != null &&
      (!RegExp(r'^[0-9]{1,5}$').hasMatch(port) ||
          int.parse(port) < 1 ||
          int.parse(port) > 65535)) {
    return t.common.invalidPort;
  }
  return null;
}

Future<Instance?> importLauncherFolder(
  BuildContext context,
  String source,
) async {
  final profiles = await launcherProfiles(source: source);
  if (!context.mounted) return null;
  // Match the core's automatic selection rules, but always inspect by key.
  final profile = switch (profiles) {
    [LauncherProfile(shared: false, loader: 'Vanilla' || 'Fabric')] =>
      profiles.single,
    _ => await showAppDialog<LauncherProfile>(
      context: context,
      child: _LauncherPicker(profiles),
    ),
  };
  if (profile == null || !context.mounted) return null;
  final review = await inspectLauncherProfile(source: source, key: profile.key);
  if (!context.mounted) return null;
  final options = await showAppDialog<_ImportOptions>(
    context: context,
    dismissible: false,
    child: _LauncherReview(source: source, profile: profile, review: review),
  );
  if (options == null || !context.mounted) return null;
  return pendingWrites.run(
    () => importLauncher(
      preview: _preview,
      source: source,
      name: options.name,
      reuse: profile.canReuse && options.reuse,
      fingerprint: review.fingerprint,
    ),
  );
}

String _profileDescription(LauncherProfile profile) {
  final loader = profile.loader == 'Vanilla'
      ? t.common.vanilla
      : '${profile.loader} ${profile.loaderVersion}';
  return 'Minecraft ${profile.version} ($loader)';
}

class _LauncherPicker extends StatelessWidget {
  const _LauncherPicker(this.profiles);
  final List<LauncherProfile> profiles;

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: t.library.chooseLauncherProfile,
    actions: [
      TextButton(
        onPressed: () => Navigator.pop(context),
        child: Text(t.common.cancel),
      ),
    ],
    child: Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: 8,
      children: [
        for (final profile in profiles)
          Card(
            onPressed: () => Navigator.pop(context, profile),
            child: ListRow(
              title: Text(profile.name),
              subtitle: Text(
                profile.shared
                    ? '${_profileDescription(profile)}\n${t.library.sharedGameFolder}'
                    : _profileDescription(profile),
              ),
            ),
          ),
      ],
    ),
  );
}

typedef _ImportOptions = ({String name, bool reuse});

class _LauncherReview extends StatefulWidget {
  const _LauncherReview({
    required this.source,
    required this.profile,
    required this.review,
  });
  final String source;
  final LauncherProfile profile;
  final MigrationReview review;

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
    final files = t.library.fileCount(count: review.files);
    final profile = widget.profile;
    final label = t.common.instanceName;
    final instanceName = name.text.trim();
    void toggle() => setState(() => reuse = !reuse);
    return AlertDialog(
      title: t.library.importInstance,
      hasFields: true,
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: Text(t.common.cancel),
        ),
        TextButton(
          key: ValueKey(instanceName.isEmpty),
          onPressed: instanceName.isEmpty
              ? null
              : () => Navigator.pop<_ImportOptions>(context, (
                  name: instanceName,
                  reuse: reuse,
                )),
          child: Text(t.library.importAction),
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
          Text(_profileDescription(profile)),
          Text(widget.source),
          Text('$files (${fileSize(review.bytes)})'),
          if (profile.shared) Text(t.library.sharedImportWarning),
          if (profile.canReuse)
            MergeSemantics(
              child: PressRegion(
                onTap: toggle,
                shape: AppShape.all(AppCorner.sm),
                child: Row(
                  children: [
                    ExcludeFocus(
                      child: Checkbox(value: reuse, onChanged: (_) => toggle()),
                    ),
                    Expanded(child: Text(t.library.reuseSharedResources)),
                  ],
                ),
              ),
            ),
          Text(t.library.importWarning),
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
    required this.onPin,
    required this.onCopySettings,
    required this.onDuplicate,
    required this.branchItems,
    required this.onArchive,
    required this.verify,
    required this.refresh,
    required this.guard,
  });
  final Instance row;
  final bool locked;
  final void Function(String, int) onSave;
  final List<PopupMenuItem> Function() branchItems;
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
  bool savingGameNavigation = false;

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
                label: t.library.coverImage,
                extensions: const ['jpg', 'jpeg', 'png', 'webp'],
              ),
            ],
          );
    if (!clear && file == null) return;
    await _applyCover(row, file?.path);
    if (mounted) await widget.refresh();
  });

  void reviewEnvironment() => widget.guard(() async {
    await showAppDialog<void>(
      context: context,
      child: EnvironmentRecovery(
        preview: _preview,
        id: widget.row.id,
        writable: !widget.locked,
        onChanged: widget.refresh,
      ),
    );
  });

  void setGameNavigation(bool enabled) {
    final row = widget.row;
    if (savingGameNavigation || widget.locked || row.gameNavigation == null) {
      return;
    }
    setState(() => savingGameNavigation = true);
    unawaited(
      widget
          .guard(() async {
            await pendingWrites.run(
              () => setInstanceGameNavigation(
                preview: _preview,
                id: row.id,
                enabled: enabled,
              ),
            );
            await widget.refresh();
          })
          .whenComplete(() {
            if (mounted) setState(() => savingGameNavigation = false);
          }),
    );
  }

  @override
  Widget build(BuildContext context) {
    final row = widget.row;
    final locked = widget.locked;
    final dirty =
        name.text.trim().isNotEmpty &&
        (name.text.trim() != row.name || memory != row.memoryMb);
    final colors = context.colorScheme;
    final actionStyle = AppTextStyle.subheadline.of(context, emphasized: true);
    Widget setting({
      required Widget icon,
      required String title,
      required VoidCallback? onPressed,
      String? action,
      String? description,
      Widget? trailing,
    }) => ChoiceSurface(
      shape: AppShape.none,
      fill: Colors.transparent,
      onPressed: onPressed,
      child: ListRow(
        minHeight: 48,
        minVerticalPadding: 8,
        horizontalTitleGap: 8,
        leading: SizedBox.square(dimension: 20, child: icon),
        title: action == null
            ? Text(title)
            : Wrap(
                alignment: WrapAlignment.spaceBetween,
                crossAxisAlignment: WrapCrossAlignment.center,
                spacing: 8,
                children: [
                  Text(title),
                  Text(
                    action,
                    style: actionStyle.copyWith(
                      color: onPressed == null
                          ? colors.onSurface.withValues(alpha: .38)
                          : colors.primary,
                    ),
                  ),
                ],
              ),
        subtitle: description == null ? null : Text(description),
        trailing: trailing,
      ),
    );

    final save = dirty
        ? Padding(
            padding: const EdgeInsets.fromLTRB(16, 0, 16, 12),
            child: SizedBox(
              width: double.infinity,
              child: FilledButton(
                key: ValueKey(locked),
                onPressed: locked
                    ? null
                    : () => widget.onSave(name.text.trim(), memory.round()),
                child: Text(t.common.save),
              ),
            ),
          )
        : const SizedBox.shrink();
    final footerStyle = _inspectorFooterStyle(context);
    return Align(
      alignment: Alignment.topCenter,
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 560),
        child: Column(
          children: [
            Expanded(
              child: FadedScroll(
                child: ListView(
                  key: PageStorageKey(('instance-settings', row.id)),
                  primary: false,
                  children: [
                    _SettingsGroup(
                      children: [
                        ListRow(
                          minHeight: 60,
                          minVerticalPadding: 6,
                          horizontalTitleGap: 8,
                          leading: const GlyphIcon(Tabler.pencil, size: 20),
                          title: FilledInputTheme(
                            fillColor: colors.surfaceContainerHighest,
                            child: Semantics(
                              label: t.common.instanceName,
                              child: TextField(
                                controller: name,
                                decoration: InputDecoration(
                                  hintText: t.common.instanceName,
                                ),
                                onChanged: (_) => setState(() {}),
                              ),
                            ),
                          ),
                        ),
                        ListRow(
                          minVerticalPadding: 4,
                          title: _MemorySlider(
                            title: t.library.maximumMemory,
                            value: memory,
                            onChanged: (v) => setState(() => memory = v),
                          ),
                        ),
                        if (Motion.fadesOnly(context))
                          save
                        else
                          MotionSize(
                            duration: const Duration(milliseconds: 190),
                            child: save,
                          ),
                      ],
                    ),
                    const SizedBox(height: 10),
                    _SettingsGroup(
                      children: [
                        MergeSemantics(
                          child: setting(
                            icon: const GlyphIcon(Tabler.pinned, size: 20),
                            title: t.library.pinToHome,
                            onPressed: locked ? null : widget.onPin,
                            trailing: ExcludeFocus(
                              child: Switch(
                                key: ValueKey(locked),
                                value: row.pinned,
                                onChanged: locked
                                    ? null
                                    : (_) => widget.onPin(),
                              ),
                            ),
                          ),
                        ),
                        setting(
                          icon: const LocalImageIcon(),
                          title: t.library.cover,
                          action: t.library.chooseImage,
                          onPressed: () => cover(false),
                          trailing: row.coverPath == null
                              ? null
                              : TextButton(
                                  onPressed: () => cover(true),
                                  child: Text(t.common.reset),
                                ),
                        ),
                      ],
                    ),
                    const SizedBox(height: 10),
                    _SettingsGroup(
                      children: [
                        if (gameNavigationAvailable)
                          MergeSemantics(
                            child: setting(
                              icon: const GlyphIcon(
                                Tabler.arrowBarToRight,
                                size: 20,
                              ),
                              title: t.library.gameNavigation,
                              action: row.gameNavigation == null
                                  ? t.library.gameNavigationUnavailable
                                  : null,
                              description: row.gameNavigation == null
                                  ? t.library.gameNavigationRequirements
                                  : null,
                              onPressed:
                                  locked ||
                                      savingGameNavigation ||
                                      row.gameNavigation == null
                                  ? null
                                  : () =>
                                        setGameNavigation(!row.gameNavigation!),
                              trailing: ExcludeFocus(
                                child: Switch(
                                  key: ValueKey(('game-navigation', row.id)),
                                  value: row.gameNavigation ?? false,
                                  onChanged:
                                      locked ||
                                          savingGameNavigation ||
                                          row.gameNavigation == null
                                      ? null
                                      : setGameNavigation,
                                ),
                              ),
                            ),
                          ),
                        setting(
                          icon: const GlyphIcon(Tabler.box, size: 20),
                          title: t.library.gameFiles,
                          action: t.library.installOrRepair,
                          onPressed: locked ? null : widget.verify,
                        ),
                        setting(
                          icon: const GlyphIcon(Tabler.history, size: 17),
                          title: t.library.environmentRecovery,
                          description: t.library.environmentRecoveryDescription,
                          action: t.library.reviewRecovery,
                          onPressed: reviewEnvironment,
                        ),
                      ],
                    ),
                  ],
                ),
              ),
            ),
            const SizedBox(height: 12),
            Row(
              spacing: 8,
              children: [
                Expanded(
                  child: FilledButton.icon(
                    style: footerStyle,
                    onPressed: () => widget.guard(
                      () => openFolder(
                        preview: _preview,
                        id: row.id,
                        screenshots: false,
                      ),
                    ),
                    icon: const GlyphIcon(Tabler.folder, size: 18),
                    label: Text(t.common.openFolder),
                  ),
                ),
                appPopup(
                  context: context,
                  label: t.common.more,
                  targetBuilder: (open) => FilledButton.icon(
                    key: ValueKey(locked),
                    style: footerStyle,
                    onPressed: locked ? null : open,
                    icon: const GlyphIcon(Tabler.dots, size: 18),
                    label: Text(t.common.more),
                  ),
                  popupBuilder: (_) => PopupMenu(
                    items: [
                      PopupMenuItem(
                        glyph: Tabler.adjustments,
                        label: t.library.copySettings,
                        onPressed: widget.onCopySettings,
                      ),
                      PopupMenuItem(
                        glyph: Tabler.copy,
                        label: t.library.duplicateInstance,
                        onPressed: widget.onDuplicate,
                      ),
                      ...widget.branchItems(),
                      PopupMenuItem(
                        section: const PopupMenuSection(),
                        glyph: Tabler.archive,
                        label: t.library.archiveInstance,
                        danger: true,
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
