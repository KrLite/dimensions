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
  late bool gameVisible = true;
  late bool buildVisible = true;
  String? error;

  bool get canCreate =>
      !busy &&
      name.text.trim().isNotEmpty &&
      game != null &&
      gameVisible &&
      (loader == 'Vanilla' || (loaderVersion != null && buildVisible));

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
      if (game != version) gameVisible = true;
      buildVisible = true;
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

  Future<void> submit() async {
    if (!canCreate) return;
    setState(() {
      busy = true;
      error = null;
    });
    try {
      final row = await createInstance(
        name: name.text.trim(),
        version: game!.id,
        loader: loader,
        loaderVersion: loaderVersion,
        preview: _preview,
      );
      if (mounted) Navigator.pop(context, row);
    } catch (e) {
      if (!mounted) return;
      setState(() {
        busy = false;
        error = _message(e);
      });
    }
  }

  String gameKind(GameVersion v) => switch (v.kind) {
    'release' => tr('Release', '正式版'),
    'snapshot' => tr('Snapshot', '快照'),
    'old_alpha' => 'Alpha',
    'old_beta' => 'Beta',
    _ => v.kind,
  };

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
  Widget build(BuildContext context) {
    final colors = context.colorScheme;
    final types = {
      'Vanilla': tr('Vanilla', '原版'),
      'Fabric': 'Fabric',
      'Quilt': 'Quilt',
      'NeoForge': 'NeoForge',
    };
    final fill = colors.surfaceContainerHighest;
    final modded = loader != 'Vanilla';
    final heading = AppTextStyle.title2.of(context, emphasized: true);
    final loaderMenu = PopupAnchor(
      targetBuilder: (open) => PressSurface(
        fill: fill,
        shape: AppShape.all(22),
        onPressed: game == null ? null : open,
        padding: const EdgeInsets.symmetric(horizontal: 16),
        child: SizedBox(
          height: 44,
          child: Row(
            spacing: 10,
            children: [
              Expanded(
                child: Text(
                  types[loader]!,
                  style: context.listTitleStyle.copyWith(
                    color: colors.onSurface,
                  ),
                ),
              ),
              GlyphIcon(Glyphs.chevronDown, size: 16, color: colors.onSurface),
            ],
          ),
        ),
      ),
      popupBuilder: (_) => PopupMenu(
        items: [
          for (final entry in types.entries)
            PopupMenuItem(
              label: entry.value,
              checked: loader == entry.key,
              onPressed: () {
                if (mounted && !busy && game != null && loader != entry.key) {
                  select(game!, entry.key);
                }
              },
            ),
        ],
      ),
    );
    return Center(
      child: Padding(
        padding: const EdgeInsets.all(20),
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 640, maxHeight: 548),
          child: Surface(
            color: colors.surface,
            shape: AppShape.all(AppCorner.alert),
            clipBehavior: Clip.antiAlias,
            child: Padding(
              padding: const EdgeInsets.all(20),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                spacing: 14,
                children: [
                  Text(tr('New Instance', '新建实例'), style: heading),
                  Expanded(
                    child: AbsorbPointer(
                      absorbing: busy,
                      child: LayoutBuilder(
                        builder: (context, box) {
                          final narrow = box.maxWidth < 480;
                          final nameField = FilledInputTheme(
                            fillColor: fill,
                            child: TextField(
                              controller: name,
                              autofocus: true,
                              textAlignVertical: TextAlignVertical.center,
                              decoration: InputDecoration(
                                contentPadding: const EdgeInsets.symmetric(
                                  horizontal: 16,
                                ),
                                hintText: tr('Instance name', '实例名称'),
                                constraints: const BoxConstraints.tightFor(
                                  height: 44,
                                ),
                              ),
                              onSubmitted: (_) => submit(),
                            ),
                          );
                          final minecraft = games.isEmpty
                              ? Center(
                                  child: status(() => loadGames(refresh: true)),
                                )
                              : _VersionList<GameVersion>(
                                  items: games,
                                  selected: game,
                                  label: (v) => v.id,
                                  detail: gameKind,
                                  canSelect: (v) => v.supported,
                                  hint: tr(
                                    'Search Minecraft versions',
                                    '搜索 Minecraft 版本',
                                  ),
                                  onVisibility: (visible) =>
                                      setState(() => gameVisible = visible),
                                  onSelect: (v) => select(v, loader),
                                );
                          final loaderList = builds.isEmpty
                              ? Center(
                                  child: status(() => select(game!, loader)),
                                )
                              : _VersionList<String>(
                                  key: ValueKey((loader, game?.id)),
                                  items: builds,
                                  selected: loaderVersion,
                                  label: (v) => v,
                                  hint: tr(
                                    'Search $loader versions',
                                    '搜索 $loader 版本',
                                  ),
                                  onVisibility: (visible) =>
                                      setState(() => buildVisible = visible),
                                  onSelect: (v) => setState(() {
                                    buildVisible = true;
                                    loaderVersion = v;
                                    error = null;
                                  }),
                                );
                          return Column(
                            crossAxisAlignment: CrossAxisAlignment.stretch,
                            spacing: 12,
                            children: [
                              if (narrow) ...[
                                nameField,
                                loaderMenu,
                              ] else
                                Row(
                                  spacing: 12,
                                  children: [
                                    Expanded(child: nameField),
                                    Expanded(child: loaderMenu),
                                  ],
                                ),
                              Expanded(
                                child: Flex(
                                  direction: narrow
                                      ? Axis.vertical
                                      : Axis.horizontal,
                                  spacing: 12,
                                  crossAxisAlignment:
                                      CrossAxisAlignment.stretch,
                                  children: [
                                    Expanded(child: minecraft),
                                    if (modded) Expanded(child: loaderList),
                                  ],
                                ),
                              ),
                            ],
                          );
                        },
                      ),
                    ),
                  ),
                  if (error != null)
                    Semantics(
                      liveRegion: true,
                      child: Text(
                        error!,
                        maxLines: 3,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(color: colors.error),
                      ),
                    ),
                  Row(
                    mainAxisAlignment: MainAxisAlignment.end,
                    spacing: 10,
                    children: [
                      TextButton(
                        onPressed: busy ? null : () => Navigator.pop(context),
                        child: Text(tr('Cancel', '取消')),
                      ),
                      ListenableBuilder(
                        listenable: name,
                        builder: (context, _) => FilledButton(
                          key: ValueKey(canCreate),
                          onPressed: canCreate ? submit : null,
                          child: busy
                              ? ActivityIndicator(
                                  size: 18,
                                  semanticLabel: tr('Creating', '正在创建'),
                                )
                              : Text(tr('Create', '创建')),
                        ),
                      ),
                    ],
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class _VersionList<T extends Object> extends StatefulWidget {
  const _VersionList({
    super.key,
    required this.items,
    required this.selected,
    required this.label,
    required this.onSelect,
    required this.onVisibility,
    required this.hint,
    this.detail,
    this.canSelect,
  });
  final List<T> items;
  final T? selected;
  final String hint;
  final String Function(T) label;
  final String Function(T)? detail;
  final bool Function(T)? canSelect;
  final ValueChanged<T> onSelect;
  final ValueChanged<bool> onVisibility;
  @override
  State<_VersionList<T>> createState() => _VersionListState<T>();
}

class _VersionListState<T extends Object> extends State<_VersionList<T>> {
  final scroll = ScrollController();
  late List<T> matches = widget.items;
  @override
  void dispose() {
    scroll.dispose();
    super.dispose();
  }

  void search(String value) {
    final query = value.trim().toLowerCase();
    if (scroll.hasClients) scroll.jumpTo(0);
    final visible = matches.contains(widget.selected);
    setState(
      () => matches = query.isEmpty
          ? widget.items
          : widget.items
                .where(
                  (item) =>
                      widget.label(item).toLowerCase().contains(query) ||
                      (widget.detail
                              ?.call(item)
                              .toLowerCase()
                              .contains(query) ??
                          false),
                )
                .toList(growable: false),
    );
    final next = matches.contains(widget.selected);
    if (next != visible) widget.onVisibility(next);
  }

  @override
  Widget build(BuildContext context) {
    final colors = context.colorScheme;
    return Column(
      spacing: 6,
      children: [
        SearchField(
          hintText: widget.hint,
          autocorrect: false,
          fill: colors.surfaceContainerHighest,
          height: 44,
          onChanged: search,
          onSubmitted: () {
            final match = matches
                .where((v) => widget.canSelect?.call(v) ?? true)
                .firstOrNull;
            if (match != null) widget.onSelect(match);
          },
        ),
        Expanded(
          child: matches.isEmpty
              ? Center(child: Text(tr('No matches', '没有匹配的版本')))
              : Stack(
                  fit: StackFit.expand,
                  children: [
                    ListView.builder(
                      controller: scroll,
                      itemExtent: 50,
                      padding: const EdgeInsets.symmetric(vertical: 8),
                      itemCount: matches.length,
                      itemBuilder: (context, index) {
                        final item = matches[index];
                        final enabled = widget.canSelect?.call(item) ?? true;
                        final selected = item == widget.selected;
                        final detail = enabled
                            ? widget.detail?.call(item)
                            : tr('Unsupported', '不支持');
                        final ink = selected
                            ? colors.onPrimaryContainer
                            : colors.onSurface;
                        return Padding(
                          padding: const EdgeInsets.symmetric(vertical: 2),
                          child: PressSurface(
                            shape: AppShape.all(12),
                            fill: selected
                                ? colors.primaryContainer
                                : colors.surfaceContainerLow,
                            selected: selected,
                            onPressed: enabled
                                ? () => widget.onSelect(item)
                                : null,
                            padding: const EdgeInsets.symmetric(horizontal: 14),
                            child: Row(
                              spacing: 8,
                              children: [
                                Expanded(
                                  child: Text(
                                    widget.label(item),
                                    maxLines: 1,
                                    overflow: TextOverflow.ellipsis,
                                    style: context.listTitleStyle.copyWith(
                                      color: ink,
                                    ),
                                  ),
                                ),
                                if (detail != null)
                                  Text(
                                    detail,
                                    style: context.listSubtitleStyle.copyWith(
                                      color: selected
                                          ? ink
                                          : colors.onSurfaceVariant,
                                    ),
                                  ),
                                if (selected) const SelectionCheck(),
                              ],
                            ),
                          ),
                        );
                      },
                    ),
                    for (final bottom in [false, true])
                      Positioned(
                        left: 0,
                        right: 0,
                        top: bottom ? null : 0,
                        bottom: bottom ? 0 : null,
                        height: 10,
                        child: IgnorePointer(
                          child: DecoratedBox(
                            decoration: BoxDecoration(
                              gradient: LinearGradient(
                                begin: bottom
                                    ? Alignment.bottomCenter
                                    : Alignment.topCenter,
                                end: bottom
                                    ? Alignment.topCenter
                                    : Alignment.bottomCenter,
                                colors: [
                                  colors.surface,
                                  colors.surface.withValues(alpha: 0),
                                ],
                              ),
                            ),
                          ),
                        ),
                      ),
                  ],
                ),
        ),
      ],
    );
  }
}
