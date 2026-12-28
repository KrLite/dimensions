part of 'main.dart';

extension _ResourceActions on _LibraryState {
  Future<bool> confirmResource(
    String title,
    String message,
    String action,
  ) async =>
      await showFloatingDialog<bool>(
        context: context,
        child: AlertDialog(
          title: title,
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context),
              child: Text(tr('Cancel', '取消')),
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

  Widget heading(String name, String subtitle, Widget action) => Padding(
    padding: const EdgeInsets.only(bottom: 16),
    child: Row(
      spacing: 12,
      children: [
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            spacing: 4,
            children: [
              Text(
                name,
                style: AppTextStyle.title2.of(context, emphasized: true),
                maxLines: 2,
                overflow: TextOverflow.ellipsis,
              ),
              if (name != subtitle) TooltipLabel(subtitle, maxLines: 2),
            ],
          ),
        ),
        action,
      ],
    ),
  );

  Widget worldDetail(LibraryWorld world, Map<String, String> names) {
    final source = names[world.instanceId] ?? world.instanceId;
    final automatic = names[world.lastInstance] ?? source;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        heading(
          world.name,
          world.folder,
          FilledButton(
            onPressed: () => openWorld(world),
            child: Text(tr('Play', '开始游戏')),
          ),
        ),
        _SettingsGroup(
          title: tr('World', '世界'),
          children: [
            ListRow(
              leading: const GlyphIcon(_folder),
              title: Text(tr('Stored in', '所在实例')),
              subtitle: Text(source),
            ),
            ListRow(
              title: Text(tr('Independent world', '独立世界')),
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
                title: tr('Default instance', '默认实例'),
                glyph: _folder,
                selected: world.defaultInstance,
                choices: {
                  null: tr('Automatic ($automatic)', '自动（$automatic）'),
                  ...names,
                },
                onChanged: (id) => configure(world, true, id),
              ),
          ],
        ),
        Wrap(
          spacing: 8,
          runSpacing: 6,
          children: [
            if (names.length > 1)
              PopupAnchor(
                targetBuilder: (open) => TextButton(
                  onPressed: open,
                  child: Text(tr('Open with…', '使用其他实例打开…')),
                ),
                popupBuilder: (_) => PopupMenu(
                  items: [
                    for (final instance in names.entries)
                      PopupMenuItem(
                        label: instance.value,
                        onPressed: () => openWorld(world, instance.key),
                      ),
                  ],
                ),
              ),
            TextButton(
              onPressed: () => backup(world),
              child: Text(tr('Back up to…', '备份到…')),
            ),
          ],
        ),
      ],
    );
  }

  Future<void> configure(LibraryWorld world, bool independent, String? id) =>
      run(() async {
        await configureLibraryWorld(
          preview: _preview,
          id: world.id,
          independent: independent,
          defaultInstance: id,
        );
        if (mounted) await loadCatalog();
      });

  Instance targetRow(String id) =>
      widget.rows.where((r) => r.id == id && !r.archived).firstOrNull ??
      (throw tr('Choose an available instance.', '请选择可用的实例。'));

  Future<void> openWorld(
    LibraryWorld world, [
    String? instanceId,
  ]) => run(() async {
    if (!widget.signedIn) {
      widget.onAccounts();
      return;
    }
    var target = await resolveLibraryWorld(
      preview: _preview,
      id: world.id,
      instanceId: instanceId,
    );
    if (!mounted) return;
    final row = targetRow(target.instanceId);
    if (target.requiresCopy || !target.direct) {
      final ok = await confirmResource(
        target.requiresCopy
            ? tr('Open a copy?', '打开副本？')
            : tr('Open Minecraft?', '打开 Minecraft？'),
        [
          if (target.requiresCopy)
            tr(
              'Copy ${world.name} to ${row.name}. Changes will only affect the copy.',
              '将「${world.name}」复制到「${row.name}」，游戏进度只会写入副本。',
            ),
          if (!target.direct)
            tr(
              'Choose the world from the singleplayer menu.',
              '启动后请在单人游戏菜单中选择世界。',
            ),
        ].join('\n'),
        target.requiresCopy ? tr('Copy and play', '复制并启动') : tr('Launch', '启动'),
      );
      if (!mounted || !ok) return;
    }
    if (target.requiresCopy) {
      target = await copyLibraryWorld(
        preview: _preview,
        id: world.id,
        instanceId: row.id,
      );
      if (!mounted) return;
      await loadCatalog();
    }
    if (!mounted || !widget.visible) return;
    listState.selection
      ..clear()
      ..add(world.id);
    widget.onPlay(
      row,
      world: target,
      worldName: target.direct ? world.name : tr('Main menu', '主菜单'),
    );
  });

  Future<void> backup(LibraryWorld world) => run(() async {
    final dir = await getDirectoryPath(
      confirmButtonText: tr('Back up here', '备份到此处'),
    );
    if (!mounted || dir == null) return;
    final path = await backupWorldExternal(
      preview: _preview,
      id: world.instanceId,
      folder: world.folder,
      directory: dir,
    );
    if (mounted) widget.notify(tr('Backup saved to $path', '备份已保存至 $path'));
  });

  Future<String?> chooseDestination(
    Map<String, String> names,
    String title, {
    String? initial,
    String? account,
  }) {
    var id = names.containsKey(initial) ? initial : names.keys.firstOrNull;
    return showFloatingDialog<String>(
      context: context,
      child: StatefulBuilder(
        builder: (context, change) => AlertDialog(
          title: title,
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context),
              child: Text(tr('Cancel', '取消')),
            ),
            TextButton(
              onPressed: id == null ? null : () => Navigator.pop(context, id),
              child: Text(
                account == null
                    ? tr('Restore copy', '恢复为副本')
                    : tr('Join', '加入'),
              ),
            ),
          ],
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              _SettingMenu<String?>(
                title: tr('Instance', '实例'),
                glyph: _folder,
                selected: id,
                choices: names,
                subtitle: names[id] ?? tr('No instances', '还没有实例'),
                onChanged: (v) => change(() => id = v),
              ),
              if (account != null)
                ListRow(
                  leading: const GlyphIcon(_person),
                  title: Text(tr('Current account', '当前账户')),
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
      confirmButtonText: tr('Choose backup', '选择备份'),
      canCreateDirectories: false,
    );
    if (!mounted || path == null) return;
    final id = await chooseDestination(
      names,
      tr('Restore to instance', '恢复至实例'),
      initial: widget.current?.id,
    );
    if (!mounted || id == null) return;
    final folder = await restoreWorldExternal(
      preview: _preview,
      id: id,
      directory: path,
    );
    if (mounted) await loadCatalog(restored: (source: id, folder: folder));
  });

  Widget serverDetail(LibraryServer server, Map<String, String> names) {
    final unavailable = tr('Unavailable', '不可用');
    final account = widget.profiles
        .where((p) => p.id == server.accountId)
        .firstOrNull;
    final sources = server.sources.map((id) => names[id]).whereType<String>();
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        heading(
          server.name,
          server.address,
          FilledButton(
            onPressed: () => join(server, names),
            child: Text(tr('Join', '加入服务器')),
          ),
        ),
        _SettingsGroup(
          title: tr('Connection', '连接'),
          children: [
            ListRow(
              leading: const GlyphIcon(_globe),
              title: Text(switch (server.online) {
                true => tr('Online', '在线'),
                false => tr('Offline', '离线'),
                null => tr('Status unknown', '状态未知'),
              }),
            ),
            ListRow(
              leading: const GlyphIcon(_folder),
              title: Text(tr('Default instance', '默认实例')),
              subtitle: Text(
                server.instanceId == null
                    ? tr('Choose on join', '加入时选择')
                    : names[server.instanceId] ?? unavailable,
              ),
            ),
            ListRow(
              leading: const GlyphIcon(_person),
              title: Text(tr('Account', '账户')),
              subtitle: Text(
                server.accountId == null
                    ? tr('Current account', '当前账户')
                    : account?.name ?? unavailable,
              ),
            ),
            if (sources.isNotEmpty)
              ListRow(
                title: Text(tr('Found in', '来源实例')),
                subtitle: Text(sources.join(tr(', ', '、'))),
              ),
          ],
        ),
        Wrap(
          spacing: 8,
          runSpacing: 6,
          children: [
            TextButton(
              onPressed: () => join(server, names, once: true),
              child: Text(tr('Join with…', '本次使用…')),
            ),
            TextButton(
              onPressed: () => editServer(names, server),
              child: Text(tr('Edit', '编辑')),
            ),
            TextButton(
              onPressed: () => removeServer(server),
              child: Text(tr('Remove', '移除')),
            ),
          ],
        ),
      ],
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
      throw tr('Create an instance before joining.', '请先创建一个实例。');
    }
    final mismatch = server.accountId != null && server.accountId != account.id;
    if (mismatch && !once) {
      final selected = widget.profiles
          .where((p) => p.id == server.accountId)
          .firstOrNull;
      if (selected == null) {
        throw tr(
          'The saved account is unavailable. Edit this server or choose Join with…',
          '已保存的账户不可用，请编辑服务器或选择「本次使用」。',
        );
      }
      if (await confirmResource(
            tr('Switch account?', '切换账户？'),
            tr(
              'Select ${selected.name} in Accounts to join ${server.name}.',
              '加入「${server.name}」需要在账户中选择 ${selected.name}。',
            ),
            tr('Accounts', '选择账户'),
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
        tr('Join ${server.name}', '加入「${server.name}」'),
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
    final saved = await showFloatingDialog<LibraryServer>(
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

  Future<void> removeServer(LibraryServer server) => run(() async {
    final ok = await confirmResource(
      tr('Remove ${server.name}?', '移除「${server.name}」？'),
      server.sources.isEmpty
          ? server.address
          : tr(
              'Only remove it from Dimensions. Minecraft server lists stay intact.',
              '仅从 Dimensions 移除，保留游戏中的服务器记录。',
            ),
      tr('Remove', '移除'),
    );
    if (!ok || !mounted) return;
    await removeLibraryServer(preview: _preview, id: server.id);
    if (mounted) {
      compactResource = false;
      await loadCatalog();
    }
  });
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
        ? tr('Enter a name.', '请输入服务器名称。')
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
      final row = await saveLibraryServer(
        preview: _preview,
        id: widget.server?.id,
        name: name.text.trim(),
        address: address.text.trim(),
        instanceId: instance,
        accountId: account,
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
      null: tr('Current account', '当前账户'),
      for (final p in widget.profiles) p.id: p.name,
    };
    final instances = <String?, String>{
      null: tr('Choose on join', '加入时选择'),
      ...widget.names,
    };
    return PopScope<LibraryServer>(
      canPop: !saving,
      child: AlertDialog(
        hasFields: true,
        title: widget.server == null
            ? tr('Add Server', '添加服务器')
            : tr('Edit Server', '编辑服务器'),
        actions: [
          TextButton(
            onPressed: saving ? null : () => Navigator.pop(context),
            child: Text(tr('Cancel', '取消')),
          ),
          TextButton(
            onPressed: saving ? null : save,
            child: Text(tr('Save', '保存')),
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
                decoration: InputDecoration(
                  hintText: tr('Server name', '服务器名称'),
                ),
              ),
              TextField(
                controller: address,
                onSubmitted: (_) => save(),
                decoration: InputDecoration(
                  hintText: tr('Host[:port]', '地址[:端口]'),
                ),
              ),
              _SettingMenu<String?>(
                title: tr('Default instance', '默认实例'),
                glyph: _folder,
                selected: instance,
                subtitle: instances[instance] ?? tr('Unavailable', '不可用'),
                choices: instances,
                onChanged: (value) => setState(() => instance = value),
              ),
              _SettingMenu<String?>(
                title: tr('Account', '账户'),
                glyph: _person,
                selected: account,
                subtitle: accounts[account] ?? tr('Unavailable', '不可用'),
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
