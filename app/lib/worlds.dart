part of 'main.dart';

extension on World {
  Iterable<Instance> destinations(String source, List<Instance> rows) => backup
      ? const []
      : rows.where((row) => row.id != source && !row.archived);

  String get details {
    return [
      if (backup) tr('Backup', '备份'),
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
      if ((played ?? modified) > 0)
        DateTime.fromMillisecondsSinceEpoch((played ?? modified) * 1000)
            .toString()
            .substring(0, 16),
      if (folder != name) folder,
    ].join(' · ');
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
    backup: backup,
  );
  final save = world(false);
  assert(save.destinations('a', rows).single.id == 'b');
  assert(world(true).destinations('a', rows).isEmpty);
  assert(save.details == '2026-04-12 15:05 · Valley (2)');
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
  late Future<List<World>> worlds;
  World? working;

  @override
  void initState() {
    super.initState();
    assert(_testWorlds());
    refresh();
  }

  void refresh() {
    worlds = listWorlds(id: widget.row.id, preview: _preview);
  }

  Future<void> copy(World world, [Instance? destination]) async {
    if (!mounted || widget.locked || working != null) return;
    final id = widget.row.id;
    setState(() => working = world);
    try {
      await copyWorld(
        id: id,
        preview: _preview,
        folder: world.folder,
        target: destination?.id ?? id,
        action: destination != null
            ? 'copy'
            : world.backup
            ? 'restore'
            : 'backup',
      );
    } catch (e) {
      if (!mounted) return;
      setState(() => working = null);
      BannerHost.maybeOf(context)?.show(_message(e), level: BannerLevel.error);
      return;
    }
    if (!mounted) return;
    setState(() {
      working = null;
      if (destination == null) refresh();
    });
    BannerHost.maybeOf(context)?.show(
      destination != null
          ? tr('Copied to ${destination.name}', '已复制到 ${destination.name}')
          : world.backup
          ? tr('Restored as a new copy', '已恢复为新副本')
          : tr('Backup created', '已创建备份'),
      level: BannerLevel.success,
    );
  }

  Widget actions(World world) {
    if (working == world) {
      return ActivityIndicator(
        size: 20,
        semanticLabel: tr('Copying…', '正在复制…'),
      );
    }
    final disabled = widget.locked || working != null;
    return PopupAnchor(
      key: ValueKey(disabled),
      targetBuilder: (open) => TextButton(
        onPressed: disabled ? null : open,
        child: Text(
          tr('Actions', '操作'),
          semanticsLabel: tr('Actions for ${world.name}', '${world.name} 的操作'),
        ),
      ),
      popupBuilder: (_) {
        final targets = world.destinations(widget.row.id, widget.rows);
        return PopupMenu(
          items: [
            PopupMenuItem(
              label: world.backup
                  ? tr('Restore as New Copy', '恢复为新副本')
                  : tr('Back Up', '备份'),
              onPressed: () => copy(world),
            ),
            if (targets.isNotEmpty)
              PopupMenuItem(
                label: tr('Copy to Instance', '复制到实例'),
                subItems: [
                  for (final target in targets)
                    PopupMenuItem(
                      label: target.name,
                      subtitle: _description(target),
                      onPressed: () => copy(world, target),
                    ),
                ],
              ),
          ],
        );
      },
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

  @override
  Widget build(BuildContext context) => FutureBuilder<List<World>>(
    future: worlds,
    builder: (context, snapshot) {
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
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                Text(_message(error)),
                TextButton(
                  onPressed: () => setState(refresh),
                  child: Text(tr('Retry', '重试')),
                ),
              ],
            ),
          ),
        );
      }
      final items = snapshot.requireData;
      if (items.isEmpty) return Center(child: Text(tr('No worlds', '暂无世界')));
      return ListView.builder(
        itemCount: items.length,
        itemBuilder: (_, index) {
          final world = items[index];
          return ListRow(
            key: ValueKey((world.backup, world.folder)),
            padding: EdgeInsets.zero,
            leading: icon(world),
            title: Text(
              world.name,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
            ),
            subtitle: Text(
              world.details,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
            ),
            trailing: actions(world),
          );
        },
      );
    },
  );
}
