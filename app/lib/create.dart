part of 'main.dart';

Future<Instance?> _showNewInstance(
  BuildContext context, {
  required modpack.SubmitPack submit,
  required PackCatalog catalog,
}) async {
  // Build and lay out the cold creation tree before starting the route clock.
  // A blocked preparation frame is invisible; the alert still gets its full
  // original transition beginning with its first renderable frame.
  final preparation = OverlayEntry(
    builder: (_) => Positioned.fill(
      child: ExcludeSemantics(
        child: IgnorePointer(
          child: ExcludeFocus(
            excluding: true,
            child: TickerMode(
              enabled: false,
              child: Opacity(
                opacity: 0,
                child: _NewInstance(submit: submit, catalog: catalog),
              ),
            ),
          ),
        ),
      ),
    ),
  );
  Overlay.of(context).insert(preparation);
  try {
    await WidgetsBinding.instance.endOfFrame;
  } finally {
    preparation.remove();
    preparation.dispose();
  }
  if (!context.mounted) return null;
  return showFloatingDialog<Instance>(
    context: context,
    dismissible: false,
    child: _NewInstance(submit: submit, catalog: catalog),
  );
}

enum _CreationStep { source, game, loader, build, identity, packs }

class _NewInstance extends StatefulWidget {
  const _NewInstance({required this.submit, required this.catalog});
  final modpack.SubmitPack submit;
  final PackCatalog catalog;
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
          loadError = t.creation.noSupportedVersions;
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
          loadError = t.creation.noCompatibleVersions(type: type);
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
      final row = await pendingWrites.run(
        () async => createInstance(
          name: draft.name.text.trim(),
          group: draft.group.text.trim(),
          icon: await draft.resolveIcon(_preview),
          version: game!.id,
          loader: loader,
          loaderVersion: loaderVersion,
          preview: _preview,
        ),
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

  Widget status(VoidCallback retry) => loadError == null
      ? ActivityIndicator(size: 18, semanticLabel: t.common.loadingVersions)
      : Row(
          children: [
            Expanded(
              child: Semantics(liveRegion: true, child: Text(loadError!)),
            ),
            TextButton(onPressed: retry, child: Text(t.common.retry)),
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
                  fill: SurfaceLevel.card.colorOf(context.colorScheme),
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
    ('grass', t.common.custom, () => go(_CreationStep.game)),
    ('curseforge', 'CurseForge', () => packs(true)),
    ('modrinth', 'Modrinth', () => packs(false)),
  ]);

  Widget loaderGrid() => choices([
    ('grass', t.common.vanilla, () => select(game!, 'Vanilla')),
    for (final type in ['NeoForge', 'Forge', 'Fabric', 'Quilt', 'LiteLoader'])
      (type.toLowerCase(), type, () => select(game!, type)),
  ]);

  @override
  Widget build(BuildContext context) => modpack.PackBrowser(
    submit: widget.submit,
    catalog: widget.catalog,
    preview: _preview,
    curseforge: curseforge,
    onBack: () => revisit(0),
    custom: step == _CreationStep.packs ? null : page(context),
  );

  CreationSheet page(BuildContext context) {
    final labels = [
      t.common.newInstance,
      t.creation.minecraftVersion,
      t.creation.modLoader,
      if (loader != 'Vanilla') t.creation.loaderVersion(loader: loader),
      t.common.instanceDetails,
    ];
    final next = switch (step) {
      _CreationStep.game when game != null && gameVisible => () => go(
        _CreationStep.loader,
      ),
      _CreationStep.build when loaderVersion != null && buildVisible =>
        () => go(_CreationStep.identity),
      _ => null,
    };
    void back() => revisit(
      step == _CreationStep.identity ? labels.length - 2 : step.index - 1,
    );
    final forward = switch (step) {
      _CreationStep.game || _CreationStep.build => FilledButton(
        key: ValueKey(next != null),
        onPressed: next,
        child: Text(t.creation.next),
      ),
      _CreationStep.identity => ListenableBuilder(
        listenable: draft.name,
        builder: (context, _) => FilledButton(
          key: ValueKey(canCreate),
          onPressed: canCreate ? submit : null,
          child: Text(busy ? t.creation.creating : t.creation.create),
        ),
      ),
      _ => null,
    };
    Widget actions([Widget? search]) => CreationActions(
      back: busy ? null : back,
      next: forward,
      search: search,
    );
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
                actions: actions,
                filters: (refresh) => VersionFilters(
                  selected: kinds,
                  onToggle: (kind) {
                    if (!kinds.remove(kind)) kinds.add(kind);
                    refresh();
                  },
                ),
                canSelect: (v) => v.supported,
                hint: t.creation.searchMinecraftVersions,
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
            ? EmptyState(
                t.creation.noLiteLoaderBuilds(version: game!.id),
                icon: packageGlyph,
              )
            : builds.isEmpty
            ? Center(child: status(() => select(game!, loader)))
            : _VersionList<String>(
                controller: buildQuery,
                actions: actions,
                onConfirm: () => go(_CreationStep.identity),
                items: builds,
                selected: loaderVersion,
                label: (v) => v,
                hint: t.creation.searchLoaderVersions(loader: loader),
                onVisibility: (v) => setState(() => buildVisible = v),
                onSelect: (v) => setState(() {
                  loaderVersion = v;
                  buildVisible = true;
                }),
              ),
      _CreationStep.identity => CreationViewport(
        child: Column(
          spacing: 16,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text(
              'Minecraft ${game!.id} (${loaderVersion == null ? t.common.vanilla : '$loader $loaderVersion'})',
              style: context.listSubtitleStyle,
            ),
            ExcludeFocus(
              excluding: busy,
              child: IgnorePointer(
                ignoring: busy,
                child: InstanceIdentity(
                  draft: draft,
                  preview: _preview,
                  onSubmit: submit,
                ),
              ),
            ),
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
          if (step != _CreationStep.source && body is! _VersionList) actions(),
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
    required this.actions,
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
  final Widget Function(Widget) actions;
  final ValueChanged<T> onSelect;
  final VoidCallback onConfirm;
  final ValueChanged<bool> onVisibility;
  final TextEditingController controller;
  @override
  State<_VersionList<T>> createState() => _VersionListState<T>();
}

class _VersionListState<T extends Object> extends State<_VersionList<T>> {
  static const rowHeight = 50.0;
  bool animateRows = false;
  final scroll = ScrollController();
  late List<T> matches = filtered(widget.controller.text);

  @override
  void dispose() {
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
    setState(() {
      animateRows = animate;
      matches = results;
    });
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
    final field = CallbackShortcuts(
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
        height: 40,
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
    );
    return Column(
      spacing: 8,
      children: [
        Expanded(
          child: FilteredList<T>(
            items: matches,
            id: widget.label,
            scroll: scroll,
            extent: rowHeight,
            animate: animateRows,
            row: (item) => _row(item, colors),
            empty: EmptyState(
              t.creation.noMatchingVersions,
              icon: Glyphs.search,
            ),
          ),
        ),
        if (widget.filters case final filters?)
          filters(() => search(widget.controller.text, animate: true)),
        widget.actions(field),
      ],
    );
  }

  Widget _row(T item, ColorScheme colors) {
    final enabled = widget.canSelect?.call(item) ?? true;
    final selected = item == widget.selected;
    final detail = enabled ? widget.detail?.call(item) : t.creation.unsupported;
    final ink = selected ? colors.onPrimaryContainer : colors.onSurface;
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 2),
      child: SelectionSurface(
        height: rowHeight - 4,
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
            TweenAnimationBuilder<double>(
              tween: Tween(end: selected ? 1 : 0),
              duration: context.motionDuration(
                const Duration(milliseconds: 200),
              ),
              curve: Curves.easeOutCubic,
              builder: (_, amount, child) => ClipRect(
                child: Align(
                  alignment: Alignment.centerRight,
                  widthFactor: amount,
                  child: Opacity(opacity: amount, child: child),
                ),
              ),
              child: GlyphIcon(
                Glyphs.check,
                size: 22,
                color: colors.onPrimaryContainer,
              ),
            ),
          ],
        ),
      ),
    );
  }
}
