part of 'main.dart';

enum _CreationStep { source, game, loader, build, identity, packs }

class _NewInstance extends StatefulWidget {
  const _NewInstance();
  @override
  State<_NewInstance> createState() => _NewInstanceState();
}

class _NewInstanceState extends State<_NewInstance> {
  final draft = InstanceDraft();
  final gameQuery = TextEditingController();
  final buildQuery = TextEditingController();
  var step = _CreationStep.source;
  bool curseforge = false;
  List<GameVersion> games = const [];
  GameVersion? game;
  String loader = 'Vanilla';
  List<String> builds = const [];
  String? loaderVersion;
  int request = 0;
  String? loadError;
  bool busy = false;
  bool gameVisible = true;
  final kinds = <String>{'release'};
  bool buildVisible = true;
  String? error;

  bool get canCreate =>
      !busy &&
      draft.name.text.trim().isNotEmpty &&
      game != null &&
      gameVisible &&
      (loader == 'Vanilla' || (loaderVersion != null && buildVisible));

  void go(_CreationStep next) {
    setState(() {
      step = next;
      error = null;
    });
    if (next == _CreationStep.game && games.isEmpty) loadGames();
  }

  void revisit(int index) {
    request++;
    loadError = null;
    go(_CreationStep.values[index]);
  }

  @override
  void dispose() {
    draft.dispose();
    gameQuery.dispose();
    buildQuery.dispose();
    super.dispose();
  }

  Future<void> loadGames({bool refresh = false}) async {
    final current = ++request;
    if (refresh) setState(() => loadError = null);
    try {
      final versions = await gameVersions(preview: _preview, refresh: refresh);
      if (!mounted || request != current) return;
      // Prism's experimental builds are absent from Mojang's install manifest.
      final experiments = await rootBundle.loadString('assets/experiments.txt');
      if (!mounted || request != current) return;
      setState(() {
        games = [
          ...versions,
          for (final id in experiments.split('\n'))
            if (id.isNotEmpty)
              GameVersion(id: id, kind: 'experiment', supported: false),
        ];
        game = versions
            .where((v) => v.supported && kinds.contains(v.kind))
            .firstOrNull;
        gameVisible = game != null;
        if (game == null) {
          loadError = tr(
            'No supported Minecraft versions',
            '没有支持的 Minecraft 版本',
          );
        }
      });
    } catch (e) {
      if (mounted && request == current) {
        setState(() => loadError = _message(e));
      }
    }
  }

  Future<void> select(GameVersion version, String type) async {
    final current = ++request;
    if (loader == type && builds.isNotEmpty) {
      go(_CreationStep.build);
      return;
    }
    buildQuery.clear();
    setState(() {
      step = type == 'Vanilla' ? _CreationStep.identity : _CreationStep.build;
      buildVisible = true;
      game = version;
      loader = type;
      builds = const [];
      loaderVersion = null;
      loadError = error = null;
    });
    if (type == 'Vanilla' || type == 'LiteLoader') return;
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
        name: draft.name.text.trim(),
        group: draft.group.text.trim(),
        icon: draft.icon,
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

  String gameKind(String kind) => switch (kind) {
    'release' => tr('Release', '正式版'),
    'snapshot' => tr('Snapshot', '快照'),
    'old_alpha' => 'Alpha',
    'old_beta' => 'Beta',
    'experiment' => tr('Experiments', '实验性版本'),
    _ => kind,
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

  Widget choices(List<(String, String, VoidCallback?)> tiles) => LayoutBuilder(
    builder: (context, box) {
      final cols = box.maxWidth < 350 ? 2 : 3;
      final width = (box.maxWidth - (cols - 1) * 10) / cols;
      return Shortcuts(
        shortcuts: const {
          SingleActivator(LogicalKeyboardKey.enter, includeRepeats: false):
              ActivateIntent(),
          SingleActivator(
            LogicalKeyboardKey.numpadEnter,
            includeRepeats: false,
          ): ActivateIntent(),
        },
        child: SingleChildScrollView(
          child: Wrap(
            spacing: 10,
            runSpacing: 10,
            children: [
              for (final (key, label, tap) in tiles)
                ChoiceSurface(
                  onPressed: tap,
                  shape: AppShape.all(18),
                  fill: context.colorScheme.surfaceContainerLow,
                  child: SizedBox(
                    width: width,
                    height: 126,
                    child: Column(
                      mainAxisAlignment: MainAxisAlignment.center,
                      spacing: 14,
                      children: [
                        if (key == 'grass')
                          const Focus(
                            autofocus: true,
                            skipTraversal: true,
                            child: InstanceIcon('grass', size: 52),
                          )
                        else if (const {
                          'modrinth',
                          'quilt',
                          'forge',
                        }.contains(key))
                          SvgPicture.asset(
                            'assets/icons/$key.svg',
                            width: 50,
                            height: 50,
                            excludeFromSemantics: true,
                            colorFilter: key == 'modrinth'
                                ? const ColorFilter.mode(
                                    Color(0xff1bd96a),
                                    BlendMode.srcIn,
                                  )
                                : null,
                          )
                        else
                          Image.asset(
                            'assets/icons/$key.png',
                            width: 50,
                            height: 50,
                            fit: BoxFit.contain,
                            filterQuality: key == 'neoforge' || key == 'fabric'
                                ? FilterQuality.none
                                : FilterQuality.medium,
                            excludeFromSemantics: true,
                            color: key == 'curseforge'
                                ? const Color(0xfff16436)
                                : null,
                          ),
                        Text(label, style: context.listTitleStyle),
                      ],
                    ),
                  ),
                ),
            ],
          ),
        ),
      );
    },
  );

  void packs(bool cf) {
    curseforge = cf;
    go(_CreationStep.packs);
  }

  Widget sourceGrid() => choices([
    ('grass', tr('Custom', '自定义'), () => go(_CreationStep.game)),
    ('curseforge', 'CurseForge', () => packs(true)),
    ('modrinth', 'Modrinth', () => packs(false)),
  ]);

  Widget loaderGrid() => choices([
    ('grass', tr('Vanilla', '原版'), () => select(game!, 'Vanilla')),
    for (final type in ['NeoForge', 'Forge', 'Fabric', 'Quilt', 'LiteLoader'])
      (type.toLowerCase(), type, () => select(game!, type)),
  ]);

  @override
  Widget build(BuildContext context) => modpack.PackBrowser(
    preview: _preview,
    curseforge: curseforge,
    onBack: () => revisit(0),
    custom: step == _CreationStep.packs ? null : page(context),
  );

  CreationSheet page(BuildContext context) {
    final labels = [
      tr('New Instance', '新建实例'),
      tr('Minecraft version', 'Minecraft 版本'),
      tr('Mod loader', '模组加载器'),
      if (loader != 'Vanilla') tr('$loader version', '$loader 版本'),
      tr('Instance details', '实例信息'),
    ];
    final next = switch (step) {
      _CreationStep.game when game != null && gameVisible => () => go(
        _CreationStep.loader,
      ),
      _CreationStep.build when loaderVersion != null && buildVisible =>
        () => go(_CreationStep.identity),
      _ => null,
    };
    final body = switch (step) {
      _CreationStep.source => sourceGrid(),
      _CreationStep.game =>
        games.isEmpty
            ? Center(child: status(() => loadGames(refresh: true)))
            : _VersionList<GameVersion>(
                controller: gameQuery,
                onConfirm: () => go(_CreationStep.loader),
                items: games,
                selected: game,
                label: (v) => v.id,
                detail: (v) => gameKind(v.kind),
                matchesKind: (v) => kinds.contains(v.kind),
                filters: (refresh) => Wrap(
                  spacing: 10,
                  runSpacing: 4,
                  children: [
                    for (final kind in [
                      'release',
                      'snapshot',
                      'old_beta',
                      'old_alpha',
                      'experiment',
                    ])
                      Builder(
                        builder: (context) {
                          void toggle() {
                            if (!kinds.remove(kind)) kinds.add(kind);
                            refresh();
                          }

                          return ChoiceSurface(
                            onPressed: toggle,
                            fill: const Color(0x00000000),
                            selected: kinds.contains(kind),
                            shape: AppShape.all(8),
                            child: Row(
                              mainAxisSize: MainAxisSize.min,
                              children: [
                                ExcludeFocus(
                                  child: ExcludeSemantics(
                                    child: IgnorePointer(
                                      child: SizedBox.square(
                                        dimension: 32,
                                        child: OverflowBox(
                                          maxHeight: 48,
                                          maxWidth: 48,
                                          child: Checkbox(
                                            value: kinds.contains(kind),
                                            onChanged: (_) => toggle(),
                                          ),
                                        ),
                                      ),
                                    ),
                                  ),
                                ),
                                Text(gameKind(kind)),
                                const SizedBox(width: 4),
                              ],
                            ),
                          );
                        },
                      ),
                  ],
                ),
                canSelect: (v) => v.supported,
                hint: tr('Search Minecraft versions', '搜索 Minecraft 版本'),
                onVisibility: (v) => setState(() => gameVisible = v),
                onSelect: (v) => setState(() {
                  if (v != game) {
                    builds = const [];
                    loaderVersion = null;
                    loader = 'Vanilla';
                  }
                  game = v;
                  gameVisible = true;
                }),
              ),
      _CreationStep.loader => loaderGrid(),
      _CreationStep.build =>
        loader == 'LiteLoader'
            ? Center(
                child: Text(
                  tr(
                    'No supported LiteLoader builds for Minecraft ${game!.id}.',
                    'Minecraft ${game!.id} 暂无可用的 LiteLoader 版本。',
                  ),
                ),
              )
            : builds.isEmpty
            ? Center(child: status(() => select(game!, loader)))
            : _VersionList<String>(
                controller: buildQuery,
                onConfirm: () => go(_CreationStep.identity),
                items: builds,
                selected: loaderVersion,
                label: (v) => v,
                hint: tr('Search $loader versions', '搜索 $loader 版本'),
                onVisibility: (v) => setState(() => buildVisible = v),
                onSelect: (v) => setState(() {
                  loaderVersion = v;
                  buildVisible = true;
                }),
              ),
      _CreationStep.identity => SingleChildScrollView(
        child: Column(
          spacing: 16,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text(
              'Minecraft ${game!.id} (${loaderVersion == null ? tr('Vanilla', '原版') : '$loader $loaderVersion'})',
              style: context.listSubtitleStyle,
            ),
            InstanceIdentity(draft: draft, preview: _preview, onSubmit: submit),
          ],
        ),
      ),
      _CreationStep.packs => throw StateError('Pack browser handles this step'),
    };
    return CreationSheet(
      step: step == _CreationStep.identity ? labels.length - 1 : step.index,
      labels: labels,
      onBack: revisit,
      busy: busy,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: 16,
        children: [
          Flexible(child: body),
          if (error != null)
            Text(
              error!,
              maxLines: 3,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(color: context.colorScheme.error),
            ),
          if (step != _CreationStep.source)
            CreationActions(
              back: busy
                  ? null
                  : () => revisit(
                      step == _CreationStep.identity
                          ? labels.length - 2
                          : step.index - 1,
                    ),
              next: switch (step) {
                _CreationStep.game || _CreationStep.build => FilledButton(
                  key: ValueKey(next != null),
                  onPressed: next,
                  child: Text(tr('Next', '下一步')),
                ),
                _CreationStep.identity => ListenableBuilder(
                  listenable: draft.name,
                  builder: (context, _) => FilledButton(
                    key: ValueKey(canCreate),
                    onPressed: canCreate ? submit : null,
                    child: Text(
                      busy ? tr('Creating…', '正在创建…') : tr('Create', '创建'),
                    ),
                  ),
                ),
                _ => null,
              },
            ),
        ],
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
    required this.onConfirm,
    required this.onVisibility,
    required this.controller,
    required this.hint,
    this.detail,
    this.canSelect,
    this.filters,
    this.matchesKind,
  });
  final List<T> items;
  final T? selected;
  final String hint;
  final String Function(T) label;
  final String Function(T)? detail;
  final bool Function(T)? canSelect;
  final bool Function(T)? matchesKind;
  final Widget Function(VoidCallback)? filters;
  final ValueChanged<T> onSelect;
  final VoidCallback onConfirm;
  final ValueChanged<bool> onVisibility;
  final TextEditingController controller;
  @override
  State<_VersionList<T>> createState() => _VersionListState<T>();
}

class _VersionListState<T extends Object> extends State<_VersionList<T>>
    with SingleTickerProviderStateMixin {
  late final change = AnimationController(vsync: this, value: 1)
    ..addStatusListener((status) {
      if (status == AnimationStatus.completed && previous.isNotEmpty) {
        setState(() => previous = const []);
      }
    });
  List<T> previous = const [];
  static const rowHeight = 50.0;
  late final exit = change.drive(
    CurveTween(curve: const Interval(0, .45, curve: Curves.easeOut)),
  );
  late final enter = change.drive(
    CurveTween(curve: const Interval(.45, 1, curve: Curves.easeOut)),
  );
  late final slide = Tween(
    begin: const Offset(0, .18),
    end: Offset.zero,
  ).animate(enter);
  final scroll = ScrollController();
  late List<T> matches = filtered(widget.controller.text);

  @override
  void dispose() {
    change.dispose();
    scroll.dispose();
    super.dispose();
  }

  List<T> filtered(String value) {
    final query = value.trim().toLowerCase();
    if (query.isEmpty && widget.matchesKind == null) return widget.items;
    return widget.items
        .where(
          (item) =>
              (widget.matchesKind?.call(item) ?? true) &&
              (query.isEmpty ||
                  widget.label(item).toLowerCase().contains(query) ||
                  (widget.detail?.call(item).toLowerCase().contains(query) ??
                      false)),
        )
        .toList(growable: false);
  }

  void search(String value, {bool animate = false}) {
    final results = filtered(value);
    final visible = matches.contains(widget.selected);
    final duration = Motion.fadesOnly(context)
        ? const Duration(milliseconds: 100)
        : context.motionDuration(const Duration(milliseconds: 200));
    previous = animate && duration != Duration.zero ? matches : const [];
    if (scroll.hasClients) scroll.jumpTo(0);
    change.stop();
    if (animate && duration != Duration.zero) {
      change.duration = duration;
      change.forward(from: 0);
    } else {
      change.value = 1;
    }
    setState(() => matches = results);
    final next = matches.contains(widget.selected);
    if (next != visible) widget.onVisibility(next);
  }

  void move(int direction) {
    final selected = widget.selected;
    var index = selected == null ? -1 : matches.indexOf(selected);
    if (index < 0 && direction < 0) index = matches.length;
    for (
      index += direction;
      index >= 0 && index < matches.length;
      index += direction
    ) {
      final item = matches[index];
      if (!(widget.canSelect?.call(item) ?? true)) continue;
      widget.onSelect(item);
      if (!scroll.hasClients) return;
      final pos = scroll.position;
      final top = index * rowHeight;
      final bottom = top + 66 - pos.viewportDimension;
      if (top < pos.pixels || bottom > pos.pixels) {
        scroll.jumpTo(
          (top < pos.pixels ? top : bottom).clamp(0.0, pos.maxScrollExtent),
        );
      }
      break;
    }
  }

  @override
  Widget build(BuildContext context) {
    final colors = context.colorScheme;
    return Column(
      spacing: 6,
      children: [
        CallbackShortcuts(
          bindings: {
            const SingleActivator(LogicalKeyboardKey.arrowUp): () => move(-1),
            const SingleActivator(LogicalKeyboardKey.arrowDown): () => move(1),
          },
          child: SearchField(
            autofocus: true,
            controller: widget.controller,
            hintText: widget.hint,
            autocorrect: false,
            fill: colors.surfaceContainerHighest,
            height: 44,
            onChanged: search,
            onSubmitted: () {
              final match = matches.contains(widget.selected)
                  ? widget.selected
                  : matches
                        .where((v) => widget.canSelect?.call(v) ?? true)
                        .firstOrNull;
              if (match == null) return;
              widget.onSelect(match);
              widget.onConfirm();
            },
          ),
        ),
        if (widget.filters case final filters?)
          Align(
            alignment: Alignment.centerLeft,
            child: filters(() => search(widget.controller.text, animate: true)),
          ),
        Expanded(
          child: ShaderMask(
            blendMode: BlendMode.dstIn,
            shaderCallback: (bounds) {
              final edge = (10 / bounds.height).clamp(0.0, .5);
              const clear = Color(0x00000000), solid = Color(0xff000000);
              return LinearGradient(
                begin: Alignment.topCenter,
                end: Alignment.bottomCenter,
                colors: const [clear, solid, solid, clear],
                stops: [0, edge, 1 - edge, 1],
              ).createShader(bounds);
            },
            child: LayoutBuilder(
              builder: (context, constraints) {
                // A filter can add hundreds of snapshots. Animate just the rows
                // intersecting the viewport, not a controller per version.
                final count = (constraints.maxHeight / rowHeight).ceil();
                final fade = Motion.fadesOnly(context);
                bool unchanged(int i) =>
                    i < matches.length &&
                    i < previous.length &&
                    matches[i] == previous[i];
                return Stack(
                  fit: StackFit.expand,
                  children: [
                    if (matches.isEmpty)
                      FadeTransition(
                        opacity: enter,
                        child: Center(child: Text(tr('No matches', '没有匹配的版本'))),
                      )
                    else
                      ListView.builder(
                        controller: scroll,
                        itemExtent: rowHeight,
                        padding: const EdgeInsets.symmetric(vertical: 8),
                        itemCount: matches.length,
                        itemBuilder: (context, index) {
                          final item = matches[index];
                          final row = _row(item, colors);
                          if (index >= count ||
                              change.isCompleted ||
                              unchanged(index)) {
                            return row;
                          }
                          return FadeTransition(
                            opacity: enter,
                            child: fade
                                ? row
                                : SlideTransition(position: slide, child: row),
                          );
                        },
                      ),
                    for (final (index, item) in previous.take(count).indexed)
                      if (!unchanged(index))
                        Positioned(
                          top: 8 + rowHeight * index,
                          left: 0,
                          right: 0,
                          height: rowHeight,
                          child: ExcludeSemantics(
                            child: ExcludeFocus(
                              child: IgnorePointer(
                                child: FadeTransition(
                                  opacity: ReverseAnimation(exit),
                                  child: _row(item, colors),
                                ),
                              ),
                            ),
                          ),
                        ),
                  ],
                );
              },
            ),
          ),
        ),
      ],
    );
  }

  Widget _row(T item, ColorScheme colors) {
    final enabled = widget.canSelect?.call(item) ?? true;
    final selected = item == widget.selected;
    final detail = enabled
        ? widget.detail?.call(item)
        : tr('Unsupported', '不支持');
    final ink = selected ? colors.onPrimary : colors.onSurface;
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 2),
      child: SelectionSurface(
        height: rowHeight - 4,
        fill: selected ? colors.primary : colors.surfaceContainerLow,
        selected: selected,
        onPressed: enabled ? () => widget.onSelect(item) : null,
        padding: const EdgeInsets.symmetric(horizontal: 14),
        child: Row(
          spacing: 8,
          children: [
            Expanded(
              child: Text(
                widget.label(item),
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: context.listTitleStyle.copyWith(color: ink),
              ),
            ),
            if (detail != null)
              Text(
                detail,
                style: context.listSubtitleStyle.copyWith(
                  color: selected ? ink : colors.onSurfaceVariant,
                ),
              ),
            if (selected) GlyphIcon(Glyphs.check, size: 22, color: ink),
          ],
        ),
      ),
    );
  }
}
