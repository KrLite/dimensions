part of 'main.dart';

extension on LocalPack {
  Switch? visibilitySwitch(VoidCallback? toggle) {
    if (folder) return null;
    final file = name.toLowerCase();
    if (!file.endsWith('.zip') && !file.endsWith('.zip.disabled')) return null;
    return Switch(
      semanticLabel: tr('Show $name in game', '在游戏内显示 $name'),
      value: enabled,
      // A broken archive can still be hidden, but not made available again.
      onChanged: toggle != null && (valid || enabled) ? (_) => toggle() : null,
    );
  }

  String get details {
    final status = !valid
        ? tr('Invalid pack', '格式无效')
        : enabled
        ? tr('Available in game', '游戏内可选')
        : tr('Hidden from game', '游戏内隐藏');
    final source = folder ? tr('Folder', '文件夹') : _size(bytes);
    return '$status · $source';
  }
}

bool _testPacks() {
  LocalPack pack(
    String name, {
    bool folder = false,
    bool valid = true,
    bool enabled = true,
  }) => LocalPack(
    name: name,
    folder: folder,
    valid: valid,
    enabled: enabled,
    bytes: 1536,
  );
  var visible = false;
  void toggle() => visible = !visible;
  assert(pack('folder.zip', folder: true).visibilitySwitch(toggle) == null);
  assert(pack('notes.txt').visibilitySwitch(toggle) == null);
  final hidden = pack('sky.ZIP.disabled', enabled: false);
  final control = hidden.visibilitySwitch(toggle)!;
  assert(!control.value);
  control.onChanged!(true);
  assert(visible);
  assert(hidden.visibilitySwitch(null)!.onChanged == null);
  assert(
    pack('broken.zip', valid: false).visibilitySwitch(toggle)!.onChanged !=
        null,
  );
  assert(
    pack(
          'broken.zip.disabled',
          valid: false,
          enabled: false,
        ).visibilitySwitch(toggle)!.onChanged ==
        null,
  );
  assert(hidden.details.endsWith('1.5 KiB'));
  assert(pack('sky.zip').details != hidden.details);
  return true;
}

class _Packs extends StatefulWidget {
  const _Packs({super.key, required this.row, required this.locked});

  final Instance row;
  final bool locked;

  @override
  State<_Packs> createState() => _PacksState();
}

class _PacksState extends State<_Packs> {
  bool shaders = false;
  bool busy = false;
  late Future<List<LocalPack>> packs;

  String get id => widget.row.id;
  bool get locked => widget.locked || busy;

  @override
  void initState() {
    super.initState();
    assert(_testPacks());
    refresh();
  }

  @override
  void didUpdateWidget(_Packs oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.row.id != id || (oldWidget.locked && !widget.locked)) {
      refresh();
    }
  }

  void refresh() {
    packs = listPacks(id: id, preview: _preview, shaders: shaders);
  }

  Future<void> run(Future<bool> Function() action) async {
    if (locked) return;
    final target = (id, shaders);
    setState(() => busy = true);
    try {
      final changed = await action();
      if (mounted && changed && target == (id, shaders)) refresh();
    } catch (error) {
      if (mounted && target == (id, shaders)) {
        BannerHost.maybeOf(context)
            ?.show(_message(error), level: BannerLevel.error);
      }
    } finally {
      if (mounted) setState(() => busy = false);
    }
  }

  Future<bool> open() async {
    await openPacks(id: id, preview: _preview, shaders: shaders);
    return false;
  }

  Future<bool> pick() async {
    final request = packs;
    final file = await openFile(
      acceptedTypeGroups: const [
        XTypeGroup(label: 'ZIP', extensions: ['zip']),
      ],
    );
    if (file == null || !mounted || request != packs || widget.locked) {
      return false;
    }
    await importPack(
      id: id,
      preview: _preview,
      shaders: shaders,
      path: file.path,
    );
    return true;
  }

  Future<bool> toggle(LocalPack pack) async {
    await togglePack(
      id: id,
      preview: _preview,
      shaders: shaders,
      name: pack.name,
    );
    return true;
  }

  Widget list(BuildContext context, AsyncSnapshot<List<LocalPack>> snapshot) {
    if (snapshot.hasError) {
      return Center(
        child: SingleChildScrollView(
          child: Semantics(
            liveRegion: true,
            child: Text(
              _message(snapshot.error!),
              style: TextStyle(color: context.colorScheme.error),
            ),
          ),
        ),
      );
    }
    final items = snapshot.data;
    if (items == null) {
      return Center(
        child: ActivityIndicator(
          size: 22,
          semanticLabel: tr('Loading packs', '正在读取资源包和光影'),
        ),
      );
    }
    if (items.isEmpty) {
      return Center(
        child: Text(
          shaders ? tr('No shaders', '暂无光影') : tr('No resource packs', '暂无资源包'),
        ),
      );
    }
    final ready = snapshot.connectionState == ConnectionState.done && !locked;
    return ListView.builder(
      itemCount: items.length,
      itemBuilder: (context, index) {
        final pack = items[index];
        return ListRow(
          key: ValueKey(pack.name),
          padding: EdgeInsets.zero,
          title: Tooltip(
            message: pack.name,
            child: Text(
              pack.name,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
            ),
          ),
          subtitle: Text(
            pack.details,
            style: pack.valid
                ? null
                : TextStyle(color: context.colorScheme.error),
          ),
          trailing: pack.visibilitySwitch(
            ready ? () => run(() => toggle(pack)) : null,
          ),
        );
      },
    );
  }

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    spacing: 8,
    children: [
      SegmentedControl<bool>(
        segments: [
          (false, tr('Resource Packs', '资源包')),
          (true, tr('Shaders', '光影')),
        ],
        value: shaders,
        onChanged: (value) {
          if (value == shaders) return;
          setState(() {
            shaders = value;
            refresh();
          });
        },
      ),
      Wrap(
        alignment: WrapAlignment.end,
        spacing: 4,
        children: [
          TextButton(
            key: ValueKey(('refresh', busy)),
            onPressed: busy ? null : () => setState(refresh),
            child: Text(tr('Refresh', '刷新')),
          ),
          TextButton(
            key: ValueKey(('folder', locked)),
            onPressed: locked ? null : () => run(open),
            child: Text(tr('Open Folder', '打开文件夹')),
          ),
          FilledButton(
            key: ValueKey(('import', locked)),
            onPressed: locked ? null : () => run(pick),
            child: Text(tr('Import ZIP…', '导入 ZIP…')),
          ),
        ],
      ),
      Expanded(
        child: FutureBuilder<List<LocalPack>>(
          key: ValueKey((id, shaders)),
          future: packs,
          builder: list,
        ),
      ),
    ],
  );
}
