part of 'main.dart';

Iterable<Instance> _worldTargets(String source, List<Instance> rows) =>
    rows.where((row) => row.id != source && !row.archived);

extension on World {
  Iterable<Instance> destinations(String source, List<Instance> rows) =>
      backup ? const [] : _worldTargets(source, rows);

  String get kind => backup ? tr('Backup', '备份') : tr('World', '世界');

  bool matches(String query) =>
      name.toLowerCase().contains(query) ||
      (folder != name && folder.toLowerCase().contains(query)) ||
      kind.toLowerCase().contains(query);

  String get details {
    final time = backup ? modified : played ?? modified;
    return [
      kind,
      if (folder != name) folder,
      // LastPlayed comes from level.dat and may exceed Dart's DateTime range.
      if (time > 0 && time <= 8640000000000)
        DateTime.fromMillisecondsSinceEpoch(time * 1000)
            .toString()
            .substring(0, 16),
      if (mode case final int m when m >= 0 && m < 4)
        [
          tr('Survival', '生存'),
          tr('Creative', '创造'),
          tr('Adventure', '冒险'),
          tr('Spectator', '旁观'),
        ][m],
      if (difficulty case final int d when d >= 0 && d < 4)
        [
          tr('Peaceful', '和平'),
          tr('Easy', '简单'),
          tr('Normal', '普通'),
          tr('Hard', '困难'),
        ][d],
    ].join(tr(', ', '，'));
  }
}

bool _testWorlds() {
  Instance row(String id, {bool archived = false}) => Instance(
    id: id,
    name: 'Survival',
    version: '26.4.1',
    loader: 'Vanilla',
    loaderVersion: null,
    archived: archived,
    pinned: false,
    memoryMb: 2048,
    lastPlayed: 0,
  );
  final rows = [row('a'), row('b'), row('c', archived: true)];
  final time = DateTime(2026, 4, 12, 15, 5).millisecondsSinceEpoch ~/ 1000;
  World world(bool backup) => World(
    name: '山谷',
    folder: 'Valley (2)',
    icon: null,
    modified: time,
    played: time - 3600,
    backup: backup,
  );
  final save = world(false);
  final snapshot = world(true);
  assert(save.destinations('a', rows).single.id == 'b');
  assert(snapshot.destinations('a', rows).isEmpty);
  assert(save.matches('山谷') && snapshot.matches('valley (2)'));
  assert(!save.matches(snapshot.kind.toLowerCase()));
  assert(
    save.details ==
        [save.kind, 'Valley (2)', '2026-04-12 14:05'].join(tr(', ', '，')),
  );
  assert(
    snapshot.details ==
        [snapshot.kind, 'Valley (2)', '2026-04-12 15:05'].join(tr(', ', '，')),
  );
  return true;
}

class _Worlds extends StatefulWidget {
  const _Worlds({
    super.key,
    required this.row,
    required this.rows,
    required this.locked,
  });

  final Instance row;
  final List<Instance> rows;
  final bool locked;

  @override
  State<_Worlds> createState() => _WorldsState();
}

class _WorldsState extends State<_Worlds> {
  final search = TextEditingController();
  final searchFocus = FocusNode();
  late Future<List<World>> worlds;
  World? working;
  bool choosing = false;

  @override
  void initState() {
    super.initState();
    assert(_testWorlds());
    refresh();
  }

  @override
  void didUpdateWidget(_Worlds oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.locked && !widget.locked) refresh();
  }

  @override
  void dispose() {
    searchFocus.dispose();
    search.dispose();
    super.dispose();
  }

  void refresh() {
    worlds = listWorlds(id: widget.row.id, preview: _preview);
  }

  void find() {
    searchFocus.requestFocus();
    search.selection = TextSelection(
      baseOffset: 0,
      extentOffset: search.text.length,
    );
  }

  Future<Instance?> confirm(World world) {
    final source = widget.row;
    final targets = world.destinations(source.id, widget.rows);
    final names = {source.name};
    final duplicates = {
      for (final target in targets)
        if (!names.add(target.name)) target.name,
    };
    String label(Instance row) =>
        duplicates.contains(row.name) ? '${row.name} (${row.id})' : row.name;
    Instance? selected = world.backup ? source : null;
    return showFloatingDialog<Instance>(
      context: context,
      child: StatefulBuilder(
        builder: (context, update) => AlertDialog(
          title: world.backup
              ? tr('Restore as New Copy?', '恢复为新副本？')
              : tr('Copy to Instance', '复制到实例'),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context),
              child: Text(tr('Cancel', '取消')),
            ),
            TextButton(
              key: ValueKey(selected == null),
              onPressed: selected == null
                  ? null
                  : () => Navigator.pop(context, selected),
              child: Text(
                world.backup ? tr('Restore', '恢复') : tr('Copy', '复制'),
              ),
            ),
          ],
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: 8,
            children: [
              Text('${world.name}\n${world.details}'),
              if (world.backup)
                Text(
                  tr(
                    'Create an independent world in ${source.name} without changing the backup or existing worlds.',
                    '在 ${source.name} 中创建独立的世界，不会更改备份或现有世界。',
                  ),
                )
              else
                Text(tr('From ${label(source)}', '来源：${label(source)}')),
              for (final target in targets)
                Card(
                  isSelected: selected == target,
                  fill: context.colorScheme.choiceFill(selected == target),
                  onPressed: () => update(() => selected = target),
                  child: ListRow(
                    title: Text(label(target)),
                    subtitle: Text(_description(target)),
                    trailing: SelectionCheck(visible: selected == target),
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }

  Future<void> copy(World world, {bool toInstance = false}) async {
    if (widget.locked || working != null || choosing) return;
    final id = widget.row.id;
    var target = widget.row;
    if (world.backup || toInstance) {
      final request = worlds;
      choosing = true;
      final selected = await confirm(world);
      choosing = false;
      if (!mounted || selected == null || widget.locked) return;
      if (request != worlds ||
          (toInstance &&
              !world
                  .destinations(id, widget.rows)
                  .any((row) => row.id == selected.id))) {
        BannerHost.maybeOf(context)?.show(
          tr('Worlds or instances changed. Choose again.', '世界或实例已更改，请重新选择。'),
          level: BannerLevel.error,
        );
        return;
      }
      target = selected;
    }
    setState(() => working = world);
    try {
      final folder = await copyWorld(
        id: id,
        preview: _preview,
        folder: world.folder,
        target: target.id,
        action: toInstance
            ? 'copy'
            : world.backup
            ? 'restore'
            : 'backup',
      );
      if (!mounted) return;
      if (!toInstance) refresh();
      BannerHost.maybeOf(context)?.show(
        toInstance
            ? tr(
                'Copied to ${target.name}: $folder',
                '已复制到 ${target.name}：$folder',
              )
            : world.backup
            ? tr('Restored as $folder', '已恢复为 $folder')
            : tr('Backup created: $folder', '已创建备份：$folder'),
        level: BannerLevel.success,
      );
    } catch (error) {
      if (mounted) {
        BannerHost.maybeOf(context)
            ?.show(_message(error), level: BannerLevel.error);
      }
    } finally {
      if (mounted) setState(() => working = null);
    }
  }

  Widget actions(World world, bool canCopy) {
    if (working == world) {
      return ActivityIndicator(
        size: 20,
        semanticLabel: tr('Copying…', '正在复制…'),
      );
    }
    final disabled = widget.locked || working != null;
    final name = world.name == world.folder
        ? world.name
        : '${world.name}, ${world.folder}';
    Widget button(String label, VoidCallback onPressed) => TextButton(
      key: ValueKey((label, disabled)),
      onPressed: disabled ? null : onPressed,
      child: Text(label, semanticsLabel: '$label $name'),
    );
    return Wrap(
      alignment: WrapAlignment.end,
      children: [
        button(
          world.backup ? tr('Restore…', '恢复…') : tr('Back Up', '备份'),
          () => copy(world),
        ),
        if (!world.backup && canCopy)
          button(tr('Copy…', '复制…'), () => copy(world, toInstance: true)),
      ],
    );
  }

  Widget icon(World world) {
    final path = world.icon;
    Widget fallback() => ColoredBox(
      color: context.colorScheme.surfaceContainerHigh,
      child: Center(child: Text(world.name.characters.firstOrNull ?? '')),
    );
    return ExcludeSemantics(
      child: SizedBox.square(
        dimension: 40,
        child: ClipRRect(
          borderRadius: BorderRadius.circular(6),
          child: path == null
              ? fallback()
              : Image.file(
                  File(path),
                  cacheWidth: 64,
                  fit: BoxFit.cover,
                  filterQuality: FilterQuality.none,
                  errorBuilder: (_, _, _) => fallback(),
                ),
        ),
      ),
    );
  }

  Widget list(AsyncSnapshot<List<World>> snapshot, double width) {
    if (snapshot.connectionState != ConnectionState.done) {
      return Center(
        child: ActivityIndicator(
          size: 22,
          semanticLabel: tr('Loading worlds', '正在读取世界'),
        ),
      );
    }
    if (snapshot.error case final error?) {
      return Center(
        child: SingleChildScrollView(
          child: Semantics(
            liveRegion: true,
            child: Text(
              _message(error),
              style: TextStyle(color: context.colorScheme.error),
            ),
          ),
        ),
      );
    }
    final items = snapshot.requireData;
    final query = search.text.trim().toLowerCase();
    final visible = query.isEmpty
        ? items
        : items.where((world) => world.matches(query)).toList(growable: false);
    if (visible.isEmpty) {
      return Center(
        child: Semantics(
          liveRegion: true,
          child: Text(
            items.isEmpty
                ? tr('No worlds or backups', '暂无世界或备份')
                : tr('No matches', '没有匹配的世界或备份'),
          ),
        ),
      );
    }
    final canCopy = _worldTargets(widget.row.id, widget.rows).isNotEmpty;
    final compact = width < 440;
    return ListView.builder(
      key: ValueKey(query),
      itemCount: visible.length,
      itemBuilder: (_, index) {
        final world = visible[index];
        final buttons = actions(world, canCopy);
        final row = ListRow(
          padding: EdgeInsets.zero,
          leading: width < 240 ? null : icon(world),
          title: TooltipLabel(world.name, maxLines: 1),
          subtitle: TooltipLabel(world.details),
          trailing: compact ? null : buttons,
        );
        return KeyedSubtree(
          key: ValueKey((world.backup, world.folder)),
          child: compact
              ? Column(
                  crossAxisAlignment: CrossAxisAlignment.end,
                  children: [row, buttons],
                )
              : row,
        );
      },
    );
  }

  @override
  Widget build(BuildContext context) => FutureBuilder<List<World>>(
    future: worlds,
    builder: (context, snapshot) {
      final ready =
          snapshot.connectionState == ConnectionState.done && working == null;
      void reload() => setState(refresh);
      final field = SearchField(
        controller: search,
        focusNode: searchFocus,
        autofocus: true,
        hintText: tr('Search worlds and backups', '搜索世界和备份'),
        autocorrect: false,
        height: 40,
        fill: context.colorScheme.surfaceContainerHigh,
        onChanged: (_) => setState(() {}),
      );
      final button = TextButton(
        key: ValueKey(ready),
        onPressed: ready ? reload : null,
        child: Text(tr('Refresh', '刷新')),
      );
      return CallbackShortcuts(
        bindings: {
          const SingleActivator(LogicalKeyboardKey.keyF, meta: true): find,
          const SingleActivator(LogicalKeyboardKey.keyF, control: true): find,
          if (ready)
            const SingleActivator(LogicalKeyboardKey.f5, includeRepeats: false):
                reload,
          if (search.text.isNotEmpty)
            const SingleActivator(
              LogicalKeyboardKey.escape,
              includeRepeats: false,
            ): () =>
                setState(search.clear),
        },
        child: LayoutBuilder(
          builder: (context, size) {
            final scale = MediaQuery.textScalerOf(context).scale(16) / 16;
            final width = size.maxWidth / scale;
            return Column(
              spacing: 8,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                if (width < 280) ...[
                  field,
                  Align(alignment: Alignment.centerRight, child: button),
                ] else
                  Row(
                    children: [
                      Expanded(child: field),
                      button,
                    ],
                  ),
                Expanded(child: list(snapshot, width)),
              ],
            );
          },
        ),
      );
    },
  );
}
