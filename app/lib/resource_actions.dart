part of 'main.dart';

Future<bool> _confirmResource(
  BuildContext context,
  String title,
  String message,
  String action,
) async =>
    await showAppDialog<bool>(
      context: context,
      child: AlertDialog(
        title: title,
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context),
            child: Text(t.common.cancel),
          ),
          TextButton(
            onPressed: () => Navigator.pop(context, true),
            child: Text(action),
          ),
        ],
        child: Text(message),
      ),
    ) ==
    true;

extension _ResourceActions on _LibraryState {
  void resourceMenu(
    Object row,
    Map<String, String> names,
    Offset position,
    VoidCallback inspect,
  ) {
    final source = section;
    final data = catalog;
    bool active() =>
        mounted &&
        widget.visible &&
        !busy &&
        section == source &&
        identical(data, catalog);
    if (!active()) return;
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
        if (active()) action();
      },
      separate: separate,
      danger: danger,
    );

    _menuAt(position, [
      item(t.common.details, Tabler.adjustments, inspect),
      if (row is LibraryWorld) ...[
        item(
          t.resources.play,
          Tabler.playerPlay,
          () => openWorld(row),
          separate: true,
        ),
        if (names.length > 1)
          item(
            t.resources.openWith,
            Tabler.folder,
            () => openWorldWith(row, names),
          ),
        item(
          t.resources.backUpTo,
          Tabler.archive,
          () => backup(row),
          separate: true,
        ),
      ] else if (row is LibraryServer) ...[
        item(
          t.resources.join,
          Tabler.playerPlay,
          () => join(row, names),
          separate: true,
        ),
        item(
          t.resources.joinWith,
          Tabler.folder,
          () => join(row, names, once: true),
        ),
        item(
          t.resources.edit,
          Tabler.pencil,
          () => editServer(names, row),
          separate: true,
        ),
        item(
          t.common.remove,
          Tabler.trash,
          () => removeServer(row),
          separate: true,
          danger: true,
        ),
      ],
    ]);
  }

  Future<bool> confirmResource(String title, String message, String action) =>
      _confirmResource(context, title, message, action);

  Widget _resourceInspector({
    required String name,
    required String subtitle,
    required String? source,
    required Widget icon,
    required String primary,
    required VoidCallback play,
    required String alternative,
    required VoidCallback? choose,
    required List<Widget> settings,
    required Widget footer,
    Widget? status,
  }) {
    final instance = widget.rows.where((row) => row.id == source).firstOrNull;
    final data = catalog;
    final kind = section;
    void showOptions(BuildContext anchor) {
      _ContextAction item(String label, Glyph glyph, VoidCallback run) =>
          _ContextAction(label, glyph, () {
            if (anchor.mounted &&
                mounted &&
                widget.visible &&
                !busy &&
                compactResource &&
                section == kind &&
                identical(data, catalog)) {
              run();
            }
          });
      _openMenu(
        anchor,
        t.library.launchOptions,
        (_) => PopupMenu(
          items: [
            item(primary, Tabler.playerPlay, play),
            item(alternative, Tabler.folder, choose!),
          ],
        ),
      );
    }

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: 12,
      children: [
        _inspectorHeader(
          cover: instance == null
              ? ColoredBox(color: context.colorScheme.primary)
              : InstanceArt(row: instance),
          icon: icon,
          name: name,
          subtitle: subtitle,
          status: status,
          close: () => updateCatalog(() => compactResource = false),
          action: _launchControl(
            label: primary,
            play: play,
            options: t.library.launchOptions,
            showOptions: choose == null ? null : showOptions,
          ),
        ),
        Expanded(
          child: FadedScroll(
            child: ListView(
              primary: false,
              padding: EdgeInsets.zero,
              children: settings,
            ),
          ),
        ),
        footer,
      ],
    );
  }

  Widget worldDetail(LibraryWorld world, Map<String, String> names) {
    final source = names[world.instanceId] ?? world.instanceId;
    final automatic = names[world.lastInstance] ?? source;
    return _resourceInspector(
      name: world.name,
      subtitle: world.folder,
      source: world.instanceId,
      icon: _WorldIcon(world.icon, 54),
      primary: t.resources.play,
      play: () => openWorld(world),
      alternative: t.resources.openWith,
      choose: names.length > 1 ? () => openWorldWith(world, names) : null,
      settings: [
        _SettingsGroup(
          children: [
            ListRow(
              leading: const GlyphIcon(Tabler.folder, size: 20),
              title: Text(t.resources.storedIn),
              subtitle: TooltipLabel(source),
            ),
          ],
        ),
        const SizedBox(height: 10),
        AnimatedSize(
          alignment: Alignment.topCenter,
          duration: context.motionDuration(const Duration(milliseconds: 220)),
          curve: Curves.easeOutCubic,
          child: _SettingsGroup(
            children: [
              ListRow(
                leading: const GlyphIcon(Tabler.gitBranch, size: 20),
                title: Text(t.resources.independentWorld),
                trailing: Switch(
                  value: world.independent,
                  onChanged: (value) => configure(
                    world,
                    value,
                    value || world.defaultInstance == world.instanceId
                        ? world.defaultInstance
                        : null,
                  ),
                ),
              ),
              if (world.independent)
                _SettingMenu<String?>(
                  title: t.resources.defaultInstance,
                  glyph: Tabler.box,
                  selected: world.defaultInstance,
                  separateFirst: true,
                  subtitle:
                      world.defaultInstance != null &&
                          !names.containsKey(world.defaultInstance)
                      ? t.resources.unavailable
                      : null,
                  choices: {
                    null: t.resources.automaticInstance(automatic: automatic),
                    ...names,
                  },
                  onChanged: (id) => configure(world, true, id),
                ),
            ],
          ),
        ),
      ],
      footer: FilledButton.icon(
        style: _inspectorFooterStyle(context),
        onPressed: () => backup(world),
        icon: const GlyphIcon(Tabler.archive, size: 18),
        label: Text(t.resources.backUpTo),
      ),
    );
  }

  Future<void> openWorldWith(
    LibraryWorld world,
    Map<String, String> names,
  ) async {
    final data = catalog;
    final id = await chooseDestination(
      names,
      t.resources.openWith,
      initial: world.defaultInstance ?? world.instanceId,
      action: t.resources.play,
    );
    if (id != null &&
        mounted &&
        widget.visible &&
        worlds &&
        !busy &&
        identical(data, catalog)) {
      await openWorld(world, id);
    }
  }

  Future<void> configure(LibraryWorld world, bool independent, String? id) =>
      run(() async {
        await pendingWrites.run(
          () => configureLibraryWorld(
            preview: _preview,
            id: world.id,
            independent: independent,
            defaultInstance: id,
          ),
        );
        if (mounted) await loadCatalog();
      });

  Instance targetRow(String id) =>
      widget.rows.where((r) => r.id == id && !r.archived).firstOrNull ??
      (throw t.resources.chooseAvailableInstance);

  Future<void> openWorld(LibraryWorld world, [String? instanceId]) => run(
    () async {
      if (!widget.signedIn) {
        widget.onAccounts();
        return;
      }
      final launch = await resolveWorldLaunch(
        preview: _preview,
        id: world.id,
        name: world.name,
        instanceId: instanceId,
        targetRow: targetRow,
        confirm: confirmResource,
        active: () => mounted && widget.visible,
        onCopied: () async {
          if (mounted) await loadCatalog();
        },
      );
      if (!mounted || !widget.visible || launch == null) return;
      listState.selection
        ..clear()
        ..add(world.id);
      widget.onPlay(launch.row, world: launch.target, worldName: launch.title);
    },
  );

  Future<void> backup(LibraryWorld world) => run(() async {
    final dir = await getDirectoryPath(
      confirmButtonText: t.resources.backUpHere,
    );
    if (!mounted || dir == null) return;
    final path = await pendingWrites.run(
      () => backupWorldExternal(
        preview: _preview,
        id: world.instanceId,
        folder: world.folder,
        directory: dir,
      ),
    );
    if (mounted) widget.notify(t.resources.backupSaved(path: path));
  });

  Future<String?> chooseDestination(
    Map<String, String> names,
    String title, {
    required String action,
    String? initial,
    String? account,
  }) {
    var id = names.containsKey(initial) ? initial : names.keys.firstOrNull;
    return showAppDialog<String>(
      context: context,
      child: StatefulBuilder(
        builder: (context, change) => AlertDialog(
          title: title,
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context),
              child: Text(t.common.cancel),
            ),
            TextButton(
              onPressed: id == null ? null : () => Navigator.pop(context, id),
              child: Text(action),
            ),
          ],
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              _SettingMenu<String?>(
                title: t.resources.instance,
                glyph: Tabler.folder,
                selected: id,
                choices: names,
                subtitle: names[id] ?? t.common.noInstances,
                onChanged: (v) => change(() => id = v),
              ),
              if (account != null)
                ListRow(
                  leading: const GlyphIcon(Tabler.user),
                  title: Text(t.resources.currentAccount),
                  subtitle: Text(account),
                ),
            ],
          ),
        ),
      ),
    );
  }

  Future<void> restoreBackup(Map<String, String> names) => run(() async {
    final path = await getDirectoryPath(
      confirmButtonText: t.resources.chooseBackup,
      canCreateDirectories: false,
    );
    if (!mounted || path == null) return;
    final id = await chooseDestination(
      names,
      t.resources.restoreToInstance,
      action: t.resources.restoreCopy,
      initial: widget.current?.id,
    );
    if (!mounted || id == null) return;
    final folder = await pendingWrites.run(
      () => restoreWorldExternal(preview: _preview, id: id, directory: path),
    );
    if (mounted) await loadCatalog(restored: (source: id, folder: folder));
  });

  Widget serverDetail(LibraryServer server, Map<String, String> names) {
    final unavailable = t.resources.unavailable;
    final account = widget.profiles
        .where((p) => p.id == server.accountId)
        .firstOrNull;
    final sources = server.sources.map((id) => names[id]).whereType<String>();
    final style = _inspectorFooterStyle(context);
    final status = switch (server.online) {
      true => t.resources.online,
      false => t.common.offline,
      null => t.resources.statusUnknown,
    };
    return _resourceInspector(
      name: server.name,
      subtitle: server.address,
      source: server.instanceId ?? server.sources.singleOrNull,
      icon: const GlyphIcon(Tabler.world, color: Colors.white, size: 54),
      status: Align(
        alignment: AlignmentDirectional.centerStart,
        child: DecoratedBox(
          decoration: const ShapeDecoration(
            color: Color(0x99000000),
            shape: StadiumBorder(),
          ),
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
            child: TooltipLabel(
              status,
              maxLines: 1,
              style: AppTextStyle.footnote
                  .of(context)
                  .copyWith(color: Colors.white),
            ),
          ),
        ),
      ),
      primary: t.resources.join,
      play: () => join(server, names),
      alternative: t.resources.joinWith,
      choose: names.isEmpty ? null : () => join(server, names, once: true),
      settings: [
        _SettingsGroup(
          children: [
            ListRow(
              leading: const GlyphIcon(Tabler.box, size: 20),
              title: Text(t.resources.defaultInstance),
              subtitle: TooltipLabel(
                server.instanceId == null
                    ? t.resources.chooseOnJoin
                    : names[server.instanceId] ?? unavailable,
              ),
            ),
            ListRow(
              leading: const GlyphIcon(Tabler.user, size: 20),
              title: Text(t.resources.account),
              subtitle: TooltipLabel(
                server.accountId == null
                    ? t.resources.currentAccount
                    : account?.name ?? unavailable,
              ),
            ),
          ],
        ),
        if (sources.isNotEmpty) ...[
          const SizedBox(height: 10),
          _SettingsGroup(
            children: [
              ListRow(
                leading: const GlyphIcon(Tabler.folder, size: 20),
                title: Text(t.resources.foundIn),
                subtitle: Text(sources.join(t.resources.sourceSeparator)),
              ),
            ],
          ),
        ],
      ],
      footer: Row(
        spacing: 8,
        children: [
          Expanded(
            child: FilledButton.icon(
              style: style,
              onPressed: () => editServer(names, server),
              icon: const GlyphIcon(Tabler.pencil, size: 18),
              label: Text(t.resources.editServer),
            ),
          ),
          IconButton.filled(
            style: ButtonStyle.from(
              backgroundColor: context.colorScheme.errorContainer,
              foregroundColor: context.colorScheme.onErrorContainer,
            ),
            tooltip: t.common.remove,
            onPressed: () => removeServer(server),
            icon: const GlyphIcon(Tabler.trash, size: 18),
          ),
        ],
      ),
    );
  }

  Future<void> join(
    LibraryServer server,
    Map<String, String> names, {
    bool once = false,
  }) => run(() async {
    final account = widget.account;
    if (account == null) {
      widget.onAccounts();
      return;
    }
    if (names.isEmpty) {
      throw t.resources.createInstanceFirst;
    }
    final mismatch = server.accountId != null && server.accountId != account.id;
    if (mismatch && !once) {
      final selected = widget.profiles
          .where((p) => p.id == server.accountId)
          .firstOrNull;
      if (selected == null) {
        throw t.resources.savedAccountUnavailable;
      }
      if (await confirmResource(
            t.resources.confirmSwitchAccount,
            t.resources.selectAccountToJoin(
              account: selected.name,
              server: server.name,
            ),
            t.resources.selectAccount,
          ) &&
          mounted) {
        widget.onAccounts();
      }
      return;
    }
    var id = server.instanceId;
    if (once || !names.containsKey(id)) {
      id = await chooseDestination(
        names,
        t.resources.joinNamedServer(server: server.name),
        action: t.common.join,
        initial: names.containsKey(id) ? id : widget.current?.id,
        account: account.name,
      );
      if (!mounted || id == null) return;
    }
    final target = await resolveLibraryServer(
      preview: _preview,
      id: server.id,
      instanceId: id,
      accountId: account.id,
    );
    if (!mounted || !widget.visible || target.accountId != widget.account?.id) {
      return;
    }
    listState.selection
      ..clear()
      ..add(server.id);
    widget.onPlay(targetRow(target.instanceId), server: target.address);
  });

  Future<void> editServer(
    Map<String, String> names, [
    LibraryServer? server,
  ]) async {
    final saved = await showAppDialog<LibraryServer>(
      context: context,
      child: _ServerEditor(
        server: server,
        names: names,
        profiles: widget.profiles,
        initial: widget.current?.id,
      ),
    );
    if (saved != null && mounted) await loadCatalog(selectId: saved.id);
  }

  Future<void> removeServer(LibraryServer server) async {
    final ok = await confirmResource(
      t.resources.confirmRemoveServer(server: server.name),
      server.sources.isEmpty ? server.address : t.resources.removeServerNotice,
      t.common.remove,
    );
    if (!ok || !mounted) return;
    await run(() async {
      await pendingWrites.run(
        () => removeLibraryServer(preview: _preview, id: server.id),
      );
      if (mounted) {
        if (listState.selection.contains(server.id)) compactResource = false;
        await loadCatalog();
      }
    });
  }
}

class _ServerEditor extends StatefulWidget {
  const _ServerEditor({
    required this.server,
    required this.names,
    required this.profiles,
    required this.initial,
  });
  final LibraryServer? server;
  final Map<String, String> names;
  final List<Profile> profiles;
  final String? initial;
  @override
  State<_ServerEditor> createState() => _ServerEditorState();
}

class _ServerEditorState extends State<_ServerEditor> {
  late final name = TextEditingController(text: widget.server?.name);
  late final address = TextEditingController(text: widget.server?.address);
  late String? instance = widget.server == null
      ? widget.initial
      : widget.server?.instanceId;
  late String? account = widget.server?.accountId;
  bool saving = false;
  String? error;
  @override
  void dispose() {
    name.dispose();
    address.dispose();
    super.dispose();
  }

  Future<void> save() async {
    if (saving) return;
    final problem = name.text.trim().isEmpty
        ? t.resources.missingServerName
        : _serverError(address.text.trim());
    if (problem != null) {
      setState(() => error = problem);
      return;
    }
    setState(() {
      saving = true;
      error = null;
    });
    try {
      final row = await pendingWrites.run(
        () => saveLibraryServer(
          preview: _preview,
          id: widget.server?.id,
          name: name.text.trim(),
          address: address.text.trim(),
          instanceId: instance,
          accountId: account,
        ),
      );
      if (mounted) Navigator.pop(context, row);
    } catch (e) {
      if (mounted) {
        setState(() {
          saving = false;
          error = _message(e);
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final accounts = <String?, String>{
      null: t.resources.currentAccount,
      for (final p in widget.profiles) p.id: p.name,
    };
    final instances = <String?, String>{
      null: t.resources.chooseOnJoin,
      ...widget.names,
    };
    return PopScope<LibraryServer>(
      canPop: !saving,
      child: AlertDialog(
        hasFields: true,
        title: widget.server == null
            ? t.resources.addServer
            : t.resources.editServer,
        actions: [
          TextButton(
            onPressed: saving ? null : () => Navigator.pop(context),
            child: Text(t.common.cancel),
          ),
          TextButton(
            onPressed: saving ? null : save,
            child: Text(t.common.save),
          ),
        ],
        child: AbsorbPointer(
          absorbing: saving,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            spacing: 6,
            children: [
              TextField(
                controller: name,
                autofocus: true,
                textInputAction: TextInputAction.next,
                decoration: InputDecoration(hintText: t.resources.serverName),
              ),
              TextField(
                controller: address,
                onSubmitted: (_) => save(),
                decoration: InputDecoration(hintText: t.resources.hostAndPort),
              ),
              _SettingMenu<String?>(
                title: t.resources.defaultInstance,
                glyph: Tabler.folder,
                selected: instance,
                subtitle: instances[instance] ?? t.resources.unavailable,
                choices: instances,
                onChanged: (value) => setState(() => instance = value),
              ),
              _SettingMenu<String?>(
                title: t.resources.account,
                glyph: Tabler.user,
                selected: account,
                subtitle: accounts[account] ?? t.resources.unavailable,
                choices: accounts,
                onChanged: (value) => setState(() => account = value),
              ),
              if (error != null)
                Text(
                  error!,
                  style: TextStyle(color: context.colorScheme.error),
                ),
            ],
          ),
        ),
      ),
    );
  }
}
