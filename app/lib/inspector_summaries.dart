part of 'main.dart';

class _InspectorSummary extends StatefulWidget {
  const _InspectorSummary({
    super.key,
    required this.row,
    required this.tab,
    required this.revision,
    required this.expanded,
    required this.expand,
  });

  final Instance row;
  final _Tab tab;
  final int revision;
  final bool expanded;
  final VoidCallback expand;

  @override
  State<_InspectorSummary> createState() => _InspectorSummaryState();
}

class _InspectorSummaryState extends State<_InspectorSummary> {
  late Future<WidgetBuilder> summary = load();

  void refresh() {
    summary = load();
  }

  @override
  void didUpdateWidget(_InspectorSummary oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.row.id != widget.row.id ||
        oldWidget.tab != widget.tab ||
        oldWidget.revision != widget.revision) {
      refresh();
    }
  }

  Future<WidgetBuilder> load() async {
    final id = widget.row.id;
    switch (widget.tab) {
      case _Tab.logs:
        final tail = LogTail(await sessionLog(preview: _preview, id: id));
        var warnings = 0, errors = 0;
        for (final line in tail.lines) {
          switch (_severity(line)) {
            case 'ERROR':
              errors++;
            case 'WARN':
              warnings++;
          }
        }
        return (_) => logPreview(tail, warnings, errors);
      case _Tab.mods:
        final mods = await listMods(id: id, preview: _preview);
        return (_) => mods.isEmpty
            ? EmptyState(t.mods.noModsInstalled, icon: Tabler.puzzle)
            : FadedScroll(
                child: ListView(
                  primary: false,
                  children: [
                    heading(Tabler.puzzle, t.library.mods, mods.length),
                    _SettingsGroup(
                      children: [
                        for (final mod in mods.take(6))
                          entry(
                            mod.name.isEmpty ? mod.filename : mod.name,
                            mod.version,
                            icon: GlyphIcon(
                              mod.issues.isNotEmpty
                                  ? Tabler.alertCircle
                                  : mod.enabled
                                  ? Tabler.check
                                  : Tabler.x,
                              size: 16,
                            ),
                            error: mod.issues.isNotEmpty,
                          ),
                      ],
                    ),
                  ],
                ),
              );
      case _Tab.packs:
        final packs = await Future.wait([
          for (final shaders in [false, true])
            listPacks(id: id, preview: _preview, shaders: shaders),
        ]);
        return (_) => groups(
          (Tabler.stack2, t.resourcePacks.resourcePacks, packs.first.map(pack)),
          (Tabler.palette, t.resourcePacks.shaders, packs.last.map(pack)),
          t.library.noPacksOrShaders,
        );
      case _Tab.worlds:
        final items = await listWorlds(id: id, preview: _preview);
        // The bridge lists saves first, then backups, newest first in each.
        final split = items.indexWhere((item) => item.backup);
        final saves = split < 0 ? items.length : split;
        return (_) => groups(
          (Tabler.world, t.library.worlds, items.take(saves).map(world)),
          (Tabler.archive, t.library.backups, items.skip(saves).map(world)),
          t.worlds.noWorldsOrBackups,
        );
      case _Tab.photos:
        final paths = await listScreenshots(id: id, preview: _preview);
        return (_) => photos(paths);
      default:
        throw StateError('Not a summary tab: ${widget.tab}');
    }
  }

  Widget logPreview(LogTail tail, int warnings, int errors) {
    final lines = tail.lines;
    if (lines.isEmpty) {
      return EmptyState(t.common.noSessionLogYet, icon: Tabler.terminal);
    }
    final colors = context.colorScheme;
    Widget stat(String label, int value, Color color) => Expanded(
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: SurfaceLevel.card.colorOf(colors),
          borderRadius: AppRadius.md,
        ),
        child: Padding(
          padding: const EdgeInsets.symmetric(vertical: 8),
          child: Column(
            children: [
              Text(
                '$value',
                style: AppTextStyle.title3.of(context).copyWith(color: color),
              ),
              Text(label, style: context.listSubtitleStyle),
            ],
          ),
        ),
      ),
    );
    final start = math.max(0, (tail.error ?? (lines.length - 5)) - 1);
    return FadedScroll(
      child: ListView(
        primary: false,
        children: [
          Row(
            spacing: 6,
            children: [
              stat(t.library.logLines, lines.length, colors.onSurface),
              stat(
                t.library.logWarnings,
                warnings,
                warnings > 0
                    ? (colors.brightness == Brightness.dark
                          ? const Color(0xffffc567)
                          : const Color(0xff8f5000))
                    : colors.onSurfaceVariant,
              ),
              stat(
                t.library.logErrors,
                errors,
                errors > 0 ? colors.error : colors.onSurfaceVariant,
              ),
            ],
          ),
          const SizedBox(height: 10),
          for (var i = start; i < math.min(start + 6, lines.length); i++)
            Padding(
              padding: const EdgeInsets.symmetric(vertical: 2),
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                spacing: 8,
                children: [
                  Text(
                    tail.number(i),
                    style: _consoleStyle.copyWith(
                      color: i == tail.error
                          ? colors.error
                          : colors.onSurfaceVariant,
                    ),
                  ),
                  Expanded(
                    child: _logText(
                      context,
                      lines[i],
                      maxLines: i == tail.error ? 4 : 2,
                    ),
                  ),
                ],
              ),
            ),
        ],
      ),
    );
  }

  Widget heading(Glyph icon, String label, int count) => MergeSemantics(
    child: ConstrainedBox(
      constraints: const BoxConstraints(minHeight: 36),
      child: Row(
        spacing: 8,
        children: [
          GlyphIcon(
            icon,
            size: 17,
            color: context.colorScheme.onSurfaceVariant,
          ),
          Expanded(
            child: TooltipLabel(
              label,
              maxLines: 1,
              style: context.listTitleStyle,
            ),
          ),
          Text('$count', style: context.listSubtitleStyle),
        ],
      ),
    ),
  );

  Widget groups(
    (Glyph, String, Iterable<Widget>) first,
    (Glyph, String, Iterable<Widget>) second,
    String empty,
  ) {
    if (first.$3.isEmpty && second.$3.isEmpty) {
      return EmptyState(empty, icon: first.$1);
    }
    return LayoutBuilder(
      builder: (context, size) {
        // Split the available rows evenly, lending unused space to the other group.
        final rows = ((size.maxHeight - 80) ~/ 36).clamp(0, 8);
        final firstRows = math.min(
          first.$3.length,
          math.max((rows + 1) ~/ 2, rows - second.$3.length),
        );
        Widget group((Glyph, String, Iterable<Widget>) data, int limit) {
          final (icon, label, items) = data;
          return _SettingsGroup(
            children: [
              Padding(
                padding: const EdgeInsets.symmetric(horizontal: 12),
                child: heading(icon, label, items.length),
              ),
              ...items.take(limit),
            ],
          );
        }

        return FadedScroll(
          child: ListView(
            primary: false,
            children: [
              group(first, firstRows),
              const SizedBox(height: 8),
              group(second, rows - firstRows),
            ],
          ),
        );
      },
    );
  }

  Widget entry(
    String name,
    String detail, {
    Widget? icon,
    bool error = false,
  }) => ConstrainedBox(
    constraints: const BoxConstraints(minHeight: 36),
    child: Padding(
      padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 4),
      child: Row(
        spacing: 8,
        children: [
          ?icon,
          Expanded(child: TooltipLabel(name, maxLines: 1)),
          ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 130),
            child: TooltipLabel(
              detail,
              maxLines: 1,
              style: context.listSubtitleStyle.copyWith(
                color: error ? context.colorScheme.error : null,
              ),
            ),
          ),
        ],
      ),
    ),
  );

  Widget pack(LocalPack item) => entry(
    item.name,
    !item.valid
        ? t.resourcePacks.invalidPack
        : !item.enabled
        ? t.resourcePacks.hiddenFromGame
        : item.folder
        ? t.resourcePacks.folder
        : transferSize(item.bytes),
    error: !item.valid,
  );

  Widget world(World item) {
    final time = item.backup ? item.modified : item.played ?? item.modified;
    final date = time > 0 && time <= 8640000000000
        ? DateTime.fromMillisecondsSinceEpoch(time * 1000)
              .toString()
              .substring(0, 10)
        : '';
    return entry(
      item.name,
      date,
      icon: ClipRRect(
        borderRadius: BorderRadius.circular(5),
        child: SizedBox.square(
          dimension: 28,
          child: switch (item.icon) {
            final path? => Image.file(
              File(path),
              cacheWidth: 64,
              fit: BoxFit.cover,
              filterQuality: FilterQuality.none,
              excludeFromSemantics: true,
              errorBuilder: (_, _, _) =>
                  const GlyphIcon(Tabler.world, size: 16),
            ),
            null => const GlyphIcon(Tabler.world, size: 16),
          },
        ),
      ),
    );
  }

  Widget photos(List<String> paths) {
    if (paths.isEmpty) {
      return EmptyState(t.gallery.noScreenshotsYet, icon: Tabler.photo);
    }
    final width = (416 * MediaQuery.devicePixelRatioOf(context)).ceil();
    Widget image(String path, int pixels) => ClipRSuperellipse(
      borderRadius: AppRadius.md,
      child: Image(
        image: ResizeImage(
          FileImage(File(path)),
          width: pixels,
          height: pixels,
          policy: ResizeImagePolicy.fit,
        ),
        fit: BoxFit.cover,
        semanticLabel: photoName(path),
        errorBuilder: (_, _, _) => Center(
          child: Tooltip(
            message: photoName(path),
            child: GlyphIcon(
              Tabler.alertCircle,
              size: 18,
              color: context.colorScheme.error,
            ),
          ),
        ),
      ),
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        heading(Tabler.photo, t.common.screenshots, paths.length),
        Expanded(
          child: LayoutBuilder(
            builder: (context, size) {
              final height = size.maxWidth * 9 / 16;
              final layout = switch (paths.length) {
                1 => const [1],
                _ when size.maxHeight < height * .7 => [
                  math.min(3, paths.length),
                ],
                2 when size.maxHeight < height * 1.4 => const [2],
                2 => const [1, 1],
                4 => const [2, 2],
                >= 5 when size.maxHeight > height * 1.6 => const [1, 2, 2],
                _ => const [1, 2],
              };
              var index = 0;
              var units = 0;
              final strips = <Widget>[];
              for (final columns in layout) {
                final flex = columns == 1 ? 2 : 1;
                units += flex;
                strips.add(
                  Expanded(
                    flex: flex,
                    child: Row(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      spacing: 4,
                      children: [
                        for (var i = 0; i < columns; i++)
                          Expanded(
                            child: image(paths[index++], width ~/ columns),
                          ),
                      ],
                    ),
                  ),
                );
              }
              return Align(
                alignment: Alignment.topCenter,
                child: SizedBox(
                  height: height * units / 2,
                  child: Column(spacing: 4, children: strips),
                ),
              );
            },
          ),
        ),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    final (label, loading) = switch (widget.tab) {
      _Tab.logs => (t.library.openLogs, t.logs.loadingLog),
      _Tab.mods => (t.library.openMods, t.mods.loadingMods),
      _Tab.packs => (t.library.openPacks, t.resourcePacks.loadingPacks),
      _Tab.worlds => (t.library.openWorlds, t.worlds.loadingWorlds),
      _Tab.photos => (t.library.openScreenshots, t.gallery.loadingScreenshots),
      _ => throw StateError('Not a summary tab: ${widget.tab}'),
    };
    return Column(
      spacing: 10,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Expanded(
          child: FutureBuilder<WidgetBuilder>(
            future: summary,
            builder: (context, snapshot) {
              if (snapshot.connectionState != ConnectionState.done) {
                return Center(
                  child: AppActivity(size: 22, semanticLabel: loading),
                );
              }
              if (snapshot.error case final error?) {
                return Center(
                  child: SingleChildScrollView(
                    child: Column(
                      children: [
                        Semantics(
                          liveRegion: true,
                          child: Text(
                            _message(error),
                            textAlign: TextAlign.center,
                            style: context.listSubtitleStyle.copyWith(
                              color: context.colorScheme.error,
                            ),
                          ),
                        ),
                        TextButton(
                          onPressed: () => setState(refresh),
                          child: Text(t.common.retry),
                        ),
                      ],
                    ),
                  ),
                );
              }
              return snapshot.requireData(context);
            },
          ),
        ),
        FilledButton.icon(
          key: ValueKey('inspector-open-${widget.tab.name}'),
          style: _inspectorFooterStyle(context),
          icon: GlyphIcon(
            widget.expanded ? Tabler.arrowLeft : Tabler.arrowBarToRight,
            size: 18,
          ),
          onPressed: widget.expand,
          label: Text(
            widget.expanded ? t.library.backToLibrary : label,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
          ),
        ),
      ],
    );
  }
}
