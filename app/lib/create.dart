part of 'main.dart';

class _NewInstance extends StatefulWidget {
  const _NewInstance();
  @override
  State<_NewInstance> createState() => _NewInstanceState();
}

class _NewInstanceState extends State<_NewInstance> {
  final name = TextEditingController();
  List<GameVersion> games = const [];
  GameVersion? game;
  String loader = 'Vanilla';
  List<String> builds = const [];
  String? loaderVersion;
  int request = 0;
  String? loadError;
  bool busy = false;
  String? error;

  bool get canCreate =>
      !busy &&
      name.text.trim().isNotEmpty &&
      game != null &&
      (loader == 'Vanilla' || loaderVersion != null);

  @override
  void initState() {
    super.initState();
    loadGames();
  }

  @override
  void dispose() {
    name.dispose();
    super.dispose();
  }

  Future<void> loadGames({bool refresh = false}) async {
    if (refresh) setState(() => loadError = null);
    try {
      final versions = await gameVersions(preview: _preview, refresh: refresh);
      if (!mounted) return;
      final supported = versions.where((v) => v.supported);
      setState(() {
        games = versions;
        game =
            supported.where((v) => v.kind == 'release').firstOrNull ??
            supported.firstOrNull;
        if (game == null) {
          loadError = tr(
            'No supported Minecraft versions',
            '没有支持的 Minecraft 版本',
          );
        }
      });
    } catch (e) {
      if (mounted) setState(() => loadError = _message(e));
    }
  }

  Future<void> select(GameVersion version, String type) async {
    final current = ++request;
    setState(() {
      game = version;
      loader = type;
      builds = const [];
      loaderVersion = null;
      loadError = error = null;
    });
    if (type == 'Vanilla') return;
    try {
      final versions = await loaderVersions(
        preview: _preview,
        game: version.id,
        loader: type.toLowerCase(),
      );
      if (!mounted || current != request) return;
      setState(() {
        builds = versions;
        loaderVersion = versions.firstOrNull;
        if (versions.isEmpty) {
          loadError = tr('No compatible $type versions', '没有兼容的 $type 版本');
        }
      });
    } catch (e) {
      if (mounted && current == request) {
        setState(() => loadError = _message(e));
      }
    }
  }

  Future<void> submit({bool browse = false}) async {
    if (busy || (!browse && !canCreate)) return;
    setState(() {
      busy = true;
      error = null;
    });
    try {
      final row = browse
          ? await modpack.browsePacks(context, _preview)
          : await createInstance(
              name: name.text.trim(),
              version: game!.id,
              loader: loader,
              loaderVersion: loaderVersion,
              preview: _preview,
            );
      if (!mounted) return;
      if (row != null) {
        Navigator.pop(context, row);
      } else {
        setState(() => busy = false);
      }
    } catch (e) {
      if (!mounted) return;
      setState(() {
        busy = false;
        error = _message(e);
      });
    }
  }

  String gameLabel(GameVersion v) {
    final kind = switch (v.kind) {
      'release' => tr('Release', '正式版'),
      'snapshot' => tr('Snapshot', '快照'),
      'old_alpha' => tr('Old Alpha', '远古 Alpha'),
      'old_beta' => tr('Old Beta', '远古 Beta'),
      _ => v.kind,
    };
    return '${v.id} · $kind';
  }

  Widget versionField<T extends Object>({
    required String title,
    required List<T> versions,
    required T? selected,
    required String Function(T) label,
    required ValueChanged<T> onChanged,
  }) {
    Future<void> pick() async {
      if (busy) return;
      var matches = versions;

      Widget row(BuildContext context, int index) {
        final item = matches[index];
        final disabled = item is GameVersion && !item.supported;
        return Card(
          isSelected: item == selected,
          onPressed: disabled ? null : () => Navigator.pop(context, item),
          padding: const EdgeInsets.symmetric(horizontal: 12),
          child: Row(
            spacing: 8,
            children: [
              Expanded(child: Text(label(item))),
              if (disabled)
                Text(tr('Unsupported', '不支持'))
              else
                SelectionCheck(visible: item == selected),
            ],
          ),
        );
      }

      final choice = await showFloatingDialog<T>(
        context: context,
        child: StatefulBuilder(
          builder: (context, update) => AlertDialog(
            title: title,
            hasFields: true,
            actions: [
              TextButton(
                onPressed: () => Navigator.pop(context),
                child: Text(tr('Cancel', '取消')),
              ),
            ],
            child: SizedBox(
              width: 316,
              height: 48.0 + 48 * versions.length.clamp(1, 5),
              child: Column(
                spacing: 8,
                children: [
                  SearchField(
                    autofocus: true,
                    autocorrect: false,
                    height: 40,
                    fill: context.colorScheme.surfaceContainerHigh,
                    onChanged: (text) {
                      final query = text.trim().toLowerCase();
                      update(() {
                        matches = query.isEmpty
                            ? versions
                            : versions
                                  .where(
                                    (v) =>
                                        label(v).toLowerCase().contains(query),
                                  )
                                  .toList(growable: false);
                      });
                    },
                  ),
                  Expanded(
                    child: matches.isEmpty
                        ? Center(child: Text(tr('No matches', '没有匹配的版本')))
                        : ListView.builder(
                            key: ObjectKey(matches),
                            itemCount: matches.length,
                            itemBuilder: row,
                          ),
                  ),
                ],
              ),
            ),
          ),
        ),
      );
      if (mounted && choice != null && choice != selected) onChanged(choice);
    }

    return Card(
      onPressed: pick,
      child: ListRow(
        title: Text(selected == null ? title : '$title · ${label(selected)}'),
        trailing: const GlyphIcon(Glyphs.chevronDown, size: 16),
      ),
    );
  }

  Widget status(VoidCallback retry) => loadError == null
      ? ActivityIndicator(
          size: 18,
          semanticLabel: tr('Loading versions', '正在加载版本'),
        )
      : Row(
          children: [
            Expanded(
              child: Semantics(liveRegion: true, child: Text(loadError!)),
            ),
            TextButton(onPressed: retry, child: Text(tr('Retry', '重试'))),
          ],
        );

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: name,
    builder: (context, _) => AlertDialog(
      title: tr('New Instance', '新建实例'),
      hasFields: true,
      actions: [
        TextButton(
          key: ValueKey(('cancel', busy)),
          onPressed: busy ? null : () => Navigator.pop(context),
          child: Text(tr('Cancel', '取消')),
        ),
        TextButton(
          key: ValueKey(('create', canCreate)),
          onPressed: canCreate ? submit : null,
          child: busy
              ? ActivityIndicator(
                  size: 18,
                  semanticLabel: tr('Creating', '正在创建'),
                )
              : Text(tr('Create', '创建')),
        ),
      ],
      child: IgnorePointer(
        ignoring: busy,
        child: Column(
          spacing: 12,
          mainAxisSize: MainAxisSize.min,
          children: [
            TextField(
              controller: name,
              autofocus: true,
              decoration: InputDecoration(
                hintText: tr('Instance name', '实例名称'),
              ),
              onSubmitted: (_) => submit(),
            ),
            if (games.isNotEmpty)
              versionField(
                title: 'Minecraft',
                versions: games,
                selected: game,
                label: gameLabel,
                onChanged: (v) => select(v, loader),
              ),
            if (game == null)
              status(() => loadGames(refresh: true))
            else ...[
              SegmentedControl<String>(
                segments: [
                  ('Vanilla', tr('Vanilla', '原版')),
                  ('Fabric', 'Fabric'),
                  ('Quilt', 'Quilt'),
                  ('NeoForge', 'NeoForge'),
                ],
                value: loader,
                onChanged: (v) {
                  if (loader != v) select(game!, v);
                },
              ),
              if (loader != 'Vanilla')
                if (builds.isEmpty)
                  status(() => select(game!, loader))
                else
                  versionField(
                    title: loader,
                    versions: builds,
                    selected: loaderVersion,
                    label: (v) => v,
                    onChanged: (v) => setState(() {
                      loaderVersion = v;
                      error = null;
                    }),
                  ),
            ],
            if (error != null) Semantics(liveRegion: true, child: Text(error!)),
            TextButton(
              onPressed: () => submit(browse: true),
              child: Text(tr('Browse Modpacks…', '浏览整合包…')),
            ),
          ],
        ),
      ),
    ),
  );
}
