part of 'main.dart';

const _refreshIcon = Glyph([
  GlyphPath('M20 10 A8 8 0 1 0 19 16 M20 4 V10 H14', role: GlyphRole.line),
]);

extension _ResourceViews on _LibraryState {
  Widget sectionPicker() => SegmentedControl<ResourceKind>(
    value: section,
    segments: [
      (ResourceKind.instances, t.resources.instances),
      (ResourceKind.worlds, t.resources.worlds),
      (ResourceKind.servers, t.resources.servers),
    ],
    onChanged: switchSection,
  );

  bool get worlds => section == ResourceKind.worlds;
  Map<String, String> get instanceNames {
    final rows = catalog?.instances ?? const <Instance>[];
    final seen = <String>{};
    final duplicates = {
      for (final row in rows)
        if (!seen.add(row.name)) row.name,
    };
    return {
      for (final row in rows)
        row.id: duplicates.contains(row.name)
            ? '${row.name} (${row.id})'
            : row.name,
    };
  }

  Future<void> loadCatalog({
    bool rescan = false,
    String? selectId,
    ({String source, String folder})? restored,
  }) async {
    final request = ++catalogRequest;
    final requestedSection = section;
    updateCatalog(() {
      loadingCatalog = true;
      catalogError = null;
    });
    try {
      if (rescan) {
        await pendingWrites.run(() => refreshLibraryWorlds(preview: _preview));
      }
      final data = await resourceLibrary(preview: _preview);
      if (!mounted || request != catalogRequest) return;
      final ids = data.instances.map((r) => r.id).toSet();
      final worldIds = data.worlds.map((w) => w.id).toSet();
      final serverIds = data.servers.map((s) => s.id).toSet();
      widget.resources.refresh(ResourceKind.worlds, worldIds.contains);
      widget.resources.refresh(ResourceKind.servers, serverIds.contains);
      for (final kind in [ResourceKind.worlds, ResourceKind.servers]) {
        final list = widget.resources[kind];
        if (!ids.contains(list.filter)) list.filter = null;
      }
      if (restored != null) {
        selectId = data.worlds
            .where(
              (w) =>
                  w.instanceId == restored.source &&
                  w.folder == restored.folder,
            )
            .firstOrNull
            ?.id;
      }
      updateCatalog(() {
        catalog = data;
        loadingCatalog = false;
        if (listState.selection.isEmpty) compactResource = false;
        if (selectId != null && section == requestedSection) {
          search.clear();
          listState
            ..query = ''
            ..filter = null
            ..anchor = null;
          listState.selection
            ..clear()
            ..add(selectId);
          compactResource = true;
        }
      });
    } catch (e) {
      if (mounted && request == catalogRequest) {
        updateCatalog(() {
          catalogError = _message(e);
          loadingCatalog = false;
        });
      }
    }
  }

  Widget resourceLayout(bool _) {
    final data = catalog;
    final names = instanceNames;
    final list = listState;
    Widget filter(BuildContext anchor) {
      final label = names[list.filter] ?? t.common.allInstances;
      Widget menu(BuildContext _) => PopupMenu(
        items: [
          for (final (index, option) in <String?, String>{
            null: t.common.allInstances,
            ...names,
          }.entries.indexed)
            PopupMenuItem(
              section: index == 1 ? const PopupMenuSection() : null,
              label: option.value,
              checked: option.key == list.filter,
              onPressed: () {
                if (!anchor.mounted || option.key == list.filter) return;
                updateCatalog(() {
                  list.filter = option.key;
                  list.anchor = null;
                  compactResource = false;
                });
                if (scroll.hasClients) scroll.jumpTo(0);
              },
            ),
        ],
      );
      return IconButton(
        tooltip: label,
        isSelected: list.filter != null,
        icon: const GlyphIcon(_instanceFilter, size: 20),
        onPressed: () => _openMenu(anchor, label, menu),
      );
    }

    final controls = _LibraryToolbar(
      sections: sectionPicker(),
      grid: grid,
      toggleGrid: () => updateCatalog(() => grid = !grid),
      buttons: [
        if (names.length > 1 || list.filter != null) Builder(builder: filter),
        IconButton(
          key: ValueKey(loadingCatalog),
          tooltip: t.common.refresh,
          icon: loadingCatalog
              ? TickerMode(
                  enabled:
                      !context.disableAnimations && !Motion.fadesOnly(context),
                  child: const AppActivity(),
                )
              : const GlyphIcon(_refreshIcon, size: 20),
          onPressed: loadingCatalog ? null : () => loadCatalog(rescan: worlds),
        ),
      ],
    );
    if (data == null) {
      return _LibraryCanvas(
        section: section,
        archived: false,
        inspector: null,
        actions: null,
        controls: controls,
        child: Center(
          child: catalogError == null
              ? const AppActivity.page()
              : Column(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Text(catalogError!),
                    TextButton(
                      onPressed: loadCatalog,
                      child: Text(t.common.retry),
                    ),
                  ],
                ),
        ),
      );
    }
    if (worlds) {
      return browser<LibraryWorld>(
        controls,
        names,
        data.worlds,
        id: (w) => w.id,
        owner: (w) => w.instanceId,
        title: (w) => w.name,
        subtitle: (w) => w.folder == w.name ? null : w.folder,
        fields: (w) => [w.name, w.folder, names[w.instanceId]],
        matches: (w, filter) => w.instanceId == filter,
        icon: (w, size) => _WorldIcon(w.icon, size),
        details: (w) => worldDetail(w, names),
        actions: names.isEmpty
            ? null
            : FilledButton.icon(
                onPressed: () => restoreBackup(names),
                icon: const GlyphIcon(_refreshIcon, size: 18),
                label: Text(t.resources.restoreBackup),
              ),
      );
    }
    return browser<LibraryServer>(
      controls,
      names,
      data.servers,
      id: (s) => s.id,
      // Discovery is not a launch preference. Never pick an arbitrary source
      // for a server shared by multiple instances.
      owner: (s) => names.containsKey(s.instanceId)
          ? s.instanceId
          : s.sources.singleOrNull,
      title: (s) => s.name,
      subtitle: (s) => s.address,
      fields: (s) => [
        s.name,
        s.address,
        names[s.instanceId],
        ...s.sources.map((id) => names[id]),
      ],
      matches: (s, filter) =>
          s.instanceId == filter || s.sources.contains(filter),
      icon: (_, size) => GlyphIcon(_globe, size: size),
      details: (s) => serverDetail(s, names),
      actions: FilledButton.icon(
        onPressed: () => editServer(names),
        icon: const FaIcon(FontAwesomeIcons.plus, size: 16),
        label: Text(t.resources.addServer),
      ),
    );
  }

  Widget browser<T extends Object>(
    Widget controls,
    Map<String, String> names,
    List<T> rows, {
    required String Function(T) id,
    required String? Function(T) owner,
    required String Function(T) title,
    required String? Function(T) subtitle,
    required Iterable<String?> Function(T) fields,
    required bool Function(T, String) matches,
    required Widget Function(T, double) icon,
    required Widget Function(T) details,
    required Widget? actions,
  }) {
    final list = listState;
    final groups = <String?, _CatalogGroup<T>>{};
    T? chosen;
    for (final item in list.visible(
      rows,
      fields: fields,
      matchesFilter: matches,
    )) {
      final source = list.filter ?? owner(item);
      (groups[source] ??= _CatalogGroup<T>(source)).rows.add(item);
      if (compactResource && list.selection.contains(id(item))) chosen = item;
    }
    void choose(T item) => updateCatalog(() {
      list.selection
        ..clear()
        ..add(id(item));
      compactResource = true;
    });

    return _LibraryCanvas(
      section: section,
      archived: false,
      inspector: chosen == null
          ? null
          : KeyedSubtree(
              key: ValueKey((section, id(chosen))),
              child: details(chosen),
            ),
      controls: controls,
      actions: actions,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (catalogError != null)
            Text(
              catalogError!,
              maxLines: 3,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(color: context.colorScheme.error),
            ),
          Expanded(
            child: groups.isEmpty
                ? EmptyState(
                    rows.isNotEmpty
                        ? t.resources.noMatches
                        : worlds
                        ? t.resources.noWorlds
                        : t.resources.noServers,
                    icon: rows.isNotEmpty ? Glyphs.search : _globe,
                  )
                : _CatalogGroups<T>(
                    list: list,
                    scroll: scroll,
                    grid: grid,
                    visible: widget.visible,
                    rows: rows,
                    groups: groups.values,
                    names: names,
                    id: id,
                    tile: (item) => _CatalogTile(
                      grid: grid,
                      selected: item == chosen,
                      title: title(item),
                      subtitle: subtitle(item),
                      icon: icon(item, grid ? 72 : 42),
                      onChoose: () => choose(item),
                      onMenu: (position) => resourceMenu(
                        item,
                        names,
                        position,
                        () => choose(item),
                      ),
                    ),
                  ),
          ),
        ],
      ),
    );
  }
}

const _instanceFilter = Glyph([
  GlyphPath('M3 4 H21 L14 12 V18 L10 21 V12 Z', role: GlyphRole.line),
]);

class _CatalogGroup<T> {
  _CatalogGroup(this.source);
  final String? source;
  final rows = <T>[];
  double top = 0, bottom = 0;
}

class _CatalogGroups<T> extends StatefulWidget {
  const _CatalogGroups({
    required this.list,
    required this.scroll,
    required this.grid,
    required this.visible,
    required this.rows,
    required this.groups,
    required this.names,
    required this.id,
    required this.tile,
  });

  final ResourceListState list;
  final ScrollController scroll;
  final bool grid, visible;
  final List<T> rows;
  final Iterable<_CatalogGroup<T>> groups;
  final Map<String, String> names;
  final String Function(T) id;
  final Widget Function(T) tile;

  @override
  State<_CatalogGroups<T>> createState() => _CatalogGroupsState<T>();
}

class _CatalogGroupsState<T> extends State<_CatalogGroups<T>> {
  final folded = <String?>{};
  late _GroupGrid layout;
  ResourceAnchor? saved;

  @override
  void initState() {
    super.initState();
    restore();
  }

  @override
  void didUpdateWidget(_CatalogGroups<T> oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.visible &&
        (!oldWidget.visible ||
            widget.grid != oldWidget.grid ||
            widget.rows != oldWidget.rows ||
            widget.list.anchor != saved)) {
      restore();
    }
  }

  // Store the row under the pinned heading, not a flat-list index. Both
  // columns share one viewport and the number of cells per row can change.
  void remember(double pixels) {
    if (!widget.visible) return;
    var group = widget.groups.first;
    for (final candidate in widget.groups) {
      if (candidate.top <= pixels && pixels < candidate.bottom) {
        group = candidate;
        break;
      }
      if (candidate.top <= pixels && candidate.top > group.top) {
        group = candidate;
      }
    }
    final local = pixels - group.top;
    final index = folded.contains(group.source)
        ? 0
        : math.min(
            layout.getMinChildIndexForScrollOffset(local),
            group.rows.length - 1,
          );
    saved = widget.list.anchor = (
      id: widget.id(group.rows[index]),
      offset: local - layout.getGeometryForChildIndex(index).scrollOffset,
    );
  }

  void restore() {
    final anchor = widget.list.anchor;
    final id = anchor?.id ?? widget.list.selection.firstOrNull;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || !widget.visible || !widget.scroll.hasClients) return;
      final position = widget.scroll.position;
      if (id != null) {
        for (final group in widget.groups) {
          final index = group.rows.indexWhere((row) => widget.id(row) == id);
          if (index < 0) continue;
          final top =
              group.top +
              (folded.contains(group.source)
                  ? 0
                  : layout.getGeometryForChildIndex(index).scrollOffset);
          final target = (top + (anchor?.offset ?? 0)).clamp(
            0.0,
            position.maxScrollExtent,
          );
          if (target != position.pixels) position.jumpTo(target);
          break;
        }
      }
      remember(position.pixels);
    });
  }

  void toggle(_CatalogGroup<T> group) {
    if (widget.scroll.offset > group.top) widget.scroll.jumpTo(group.top);
    setState(() {
      if (!folded.remove(group.source)) folded.add(group.source);
    });
  }

  @override
  Widget build(BuildContext context) {
    final space = context.dependOnInheritedWidgetOfExactType<_GridSpace>()!;
    final grid = widget.grid;
    final scaler = MediaQuery.textScalerOf(context);
    double line(AppTextStyle style) =>
        (scaler.scale(style.size) * style.leading / style.size).ceilToDouble();
    final extent = grid
        ? 100 + 2 * line(AppTextStyle.footnote) + line(AppTextStyle.caption1)
        : math.max(
            66.0,
            24 + line(AppTextStyle.subheadline) + line(AppTextStyle.footnote),
          );
    final header = math.max(50.0, 24 + line(AppTextStyle.callout));
    return LayoutBuilder(
      builder: (context, bounds) {
        final paired =
            !grid && bounds.maxWidth >= 640 && widget.groups.length > 1;
        layout = _GroupGrid(
          space: space,
          width: paired ? (bounds.maxWidth - 12) / 2 : bounds.maxWidth,
          stride: extent + 8,
          grid: grid,
          rtl: Directionality.of(context) == TextDirection.rtl,
        );
        final tops = [0.0, 0.0];
        for (final (index, group) in widget.groups.indexed) {
          final lane = paired ? index % 2 : 0;
          group.top = tops[lane];
          group.bottom = group.top + header;
          if (!folded.contains(group.source)) {
            group.bottom += layout.computeMaxScrollOffset(group.rows.length);
          }
          tops[lane] = group.bottom + 12;
        }
        return NotificationListener<ScrollUpdateNotification>(
          onNotification: (event) {
            if (event.depth == 0) remember(event.metrics.pixels);
            return false;
          },
          child: FadedScroll(
            fadeTop: false,
            child: CustomScrollView(
              controller: widget.scroll,
              slivers: [
                if (paired)
                  SliverCrossAxisGroup(
                    slivers: [
                      for (final lane in [0, 1])
                        SliverPadding(
                          padding: EdgeInsets.only(
                            left: lane == 1 ? 6 : 0,
                            right: lane == 0 ? 6 : 0,
                          ),
                          sliver: SliverMainAxisGroup(
                            slivers: [
                              for (final (index, group)
                                  in widget.groups.indexed)
                                if (index % 2 == lane) section(group, header),
                            ],
                          ),
                        ),
                    ],
                  )
                else
                  for (final group in widget.groups) section(group, header),
                const SliverToBoxAdapter(child: SizedBox(height: 90)),
              ],
            ),
          ),
        );
      },
    );
  }

  Widget section(_CatalogGroup<T> group, double header) {
    final colors = context.colorScheme;
    final card = SurfaceLevel.card.colorOf(colors);
    final open = !folded.contains(group.source);
    final rows = group.rows;
    final duration = Motion.fadesOnly(context)
        ? Duration.zero
        : context.motionDuration(const Duration(milliseconds: 180));
    final heading = Semantics(
      header: true,
      expanded: open,
      child: Container(
        height: header,
        color: card,
        padding: const EdgeInsets.all(4),
        child: ChoiceSurface(
          shape: AppShape.all(AppCorner.xl - 4),
          fill: Colors.transparent,
          onPressed: () => toggle(group),
          padding: const EdgeInsets.symmetric(horizontal: 12),
          child: Row(
            spacing: 8,
            children: [
              Expanded(
                child: Text(
                  widget.names[group.source] ??
                      group.source ??
                      t.resources.chooseOnJoin,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: AppTextStyle.callout
                      .of(context, emphasized: true)
                      .copyWith(color: colors.onSurface),
                ),
              ),
              Text(
                '${rows.length}',
                style: AppTextStyle.footnote
                    .of(context)
                    .toTabular
                    .copyWith(color: colors.onSurfaceVariant),
              ),
              AnimatedRotation(
                key: ValueKey(duration),
                turns: open ? 0 : -.25,
                duration: duration,
                child: GlyphIcon(
                  Glyphs.chevronDown,
                  size: 18,
                  color: colors.onSurfaceVariant,
                ),
              ),
            ],
          ),
        ),
      ),
    );
    final body = SliverPadding(
      padding: const EdgeInsets.only(bottom: 12),
      sliver: SliverClipRRect(
        borderRadius: AppRadius.xl,
        sliver: DecoratedSliver(
          decoration: BoxDecoration(color: card),
          sliver: SliverMainAxisGroup(
            slivers: [
              PinnedHeaderSliver(child: heading),
              if (open)
                SliverPadding(
                  padding: const EdgeInsets.symmetric(horizontal: 8),
                  sliver: SliverGrid.builder(
                    gridDelegate: layout,
                    itemCount: rows.length,
                    itemBuilder: (_, index) {
                      final opacity = layout.opacity(index);
                      return Padding(
                        key: ValueKey(widget.id(rows[index])),
                        padding: const EdgeInsets.only(bottom: 8),
                        child: IgnorePointer(
                          ignoring: opacity < .5,
                          child: Opacity(
                            opacity: opacity,
                            child: widget.tile(rows[index]),
                          ),
                        ),
                      );
                    },
                  ),
                ),
            ],
          ),
        ),
      ),
    );
    return SliverLayoutBuilder(
      key: ValueKey(group.source),
      builder: (_, constraints) {
        // Avoid building the first tile of every offscreen instance.
        final extent = group.bottom - group.top;
        if (constraints.remainingCacheExtent <= 0 ||
            constraints.scrollOffset + constraints.cacheOrigin >= extent) {
          return SliverPadding(padding: EdgeInsets.only(bottom: extent + 12));
        }
        return body;
      },
    );
  }
}

class _CatalogTile extends StatelessWidget {
  const _CatalogTile({
    required this.grid,
    required this.selected,
    required this.title,
    required this.subtitle,
    required this.icon,
    required this.onChoose,
    required this.onMenu,
  });
  final bool grid, selected;
  final String title;
  final String? subtitle;
  final Widget icon;
  final VoidCallback onChoose;
  final ValueChanged<Offset> onMenu;

  @override
  Widget build(BuildContext context) {
    final colors = context.colorScheme;
    final labels = Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: grid
          ? CrossAxisAlignment.center
          : CrossAxisAlignment.start,
      spacing: 2,
      children: [
        Text(
          title,
          maxLines: grid ? 2 : 1,
          textAlign: grid ? TextAlign.center : TextAlign.start,
          overflow: TextOverflow.ellipsis,
          style: (grid ? AppTextStyle.footnote : AppTextStyle.subheadline)
              .of(context, emphasized: true)
              .copyWith(color: colors.onSurface),
        ),
        if (subtitle case final text?)
          Text(
            text,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: (grid ? AppTextStyle.caption1 : AppTextStyle.footnote)
                .of(context)
                .copyWith(color: colors.onSurfaceVariant),
          ),
      ],
    );
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onSecondaryTapUp: (event) => onMenu(event.globalPosition),
      child: ChoiceSurface(
        shape: AppShape.md,
        selected: selected,
        fill: selected
            ? colors.primaryContainer
            : grid
            ? Colors.transparent
            : SurfaceLevel.block.colorOf(colors),
        onPressed: onChoose,
        child: grid
            ? Padding(
                padding: const EdgeInsets.fromLTRB(6, 10, 6, 4),
                child: Column(spacing: 8, children: [icon, labels]),
              )
            : Padding(
                padding: const EdgeInsets.symmetric(horizontal: 12),
                child: Row(
                  spacing: 12,
                  children: [
                    icon,
                    Expanded(child: labels),
                  ],
                ),
              ),
      ),
    );
  }
}

class _WorldIcon extends StatelessWidget {
  const _WorldIcon(this.path, this.size);
  final String? path;
  final double size;
  @override
  Widget build(BuildContext context) {
    final fallback = InstanceIcon('grass', size: size);
    if (path == null) return fallback;
    return ClipRRect(
      borderRadius: BorderRadius.circular(6),
      child: Image.file(
        File(path!),
        width: size,
        height: size,
        cacheWidth: 64,
        fit: BoxFit.cover,
        filterQuality: FilterQuality.none,
        errorBuilder: (_, _, _) => fallback,
      ),
    );
  }
}
