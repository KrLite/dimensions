part of 'main.dart';

const _refreshIcon = Glyph([
  GlyphPath('M20 10 A8 8 0 1 0 19 16 M20 4 V10 H14', role: GlyphRole.line),
]);

extension _ResourceViews on _LibraryState {
  Widget sectionPicker() => SegmentedControl<ResourceKind>(
    value: section,
    segments: [
      (ResourceKind.instances, tr('Instances', '实例')),
      (ResourceKind.worlds, tr('Worlds', '世界')),
      (ResourceKind.servers, tr('Servers', '服务器')),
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
    updateCatalog(() {
      loadingCatalog = true;
      catalogError = null;
    });
    try {
      if (rescan) await refreshLibraryWorlds(preview: _preview);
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
        if (selectId != null) {
          catalogSearch.clear();
          listState
            ..query = ''
            ..filter = null
            ..anchor = null;
          listState.selection
            ..clear()
            ..add(selectId);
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

  Widget resourceLayout(bool compact) {
    final data = catalog;
    final names = instanceNames;
    if (data == null) {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          SizedBox(
            width: compact ? double.infinity : 250,
            child: sectionPicker(),
          ),
          Expanded(
            child: Center(
              child: catalogError == null
                  ? const ActivityIndicator.page()
                  : Column(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        Text(catalogError!),
                        TextButton(
                          onPressed: loadCatalog,
                          child: Text(tr('Retry', '重试')),
                        ),
                      ],
                    ),
            ),
          ),
        ],
      );
    }
    if (worlds) {
      return browser<LibraryWorld>(
        compact,
        names,
        data.worlds,
        id: (w) => w.id,
        title: (w) => w.name,
        subtitle: (w) {
          final source = names[w.instanceId];
          if (source == null) return w.folder;
          return w.name == w.folder ? source : '$source / ${w.folder}';
        },
        fields: (w) => [w.name, w.folder, names[w.instanceId]],
        matches: (w, filter) => w.instanceId == filter,
        icon: (w) => _WorldIcon(w.icon),
        details: (w) => worldDetail(w, names),
      );
    }
    return browser<LibraryServer>(
      compact,
      names,
      data.servers,
      id: (s) => s.id,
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
      icon: (_) => const GlyphIcon(_globe),
      details: (s) => serverDetail(s, names),
    );
  }

  Widget browser<T extends Object>(
    bool compact,
    Map<String, String> names,
    List<T> rows, {
    required String Function(T) id,
    required String Function(T) title,
    required String Function(T) subtitle,
    required Iterable<String?> Function(T) fields,
    required bool Function(T, String) matches,
    required Widget Function(T) icon,
    required Widget Function(T) details,
  }) {
    final list = listState;
    final visible = list
        .visible(rows, fields: fields, matchesFilter: matches)
        .toList(growable: false);
    final chosen =
        visible.where((e) => list.selection.contains(id(e))).firstOrNull ??
        visible.firstOrNull;
    void choose(T item) {
      updateCatalog(() {
        list.selection
          ..clear()
          ..add(id(item));
        compactResource = true;
      });
    }

    Widget detail(T item) => ListView(
      key: ValueKey(id(item)),
      children: [
        if (compact)
          Align(
            alignment: Alignment.centerLeft,
            child: TextButton(
              onPressed: () => updateCatalog(() => compactResource = false),
              child: Text(tr('Back', '返回')),
            ),
          ),
        details(item),
      ],
    );
    if (compact && compactResource && chosen != null) return detail(chosen);
    final all = tr('All instances', '全部实例');
    final side = Column(
      spacing: 10,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        sectionPicker(),
        Row(
          spacing: 6,
          children: [
            Expanded(
              child: SearchField(
                key: ValueKey(section),
                controller: catalogSearch,
                focusNode: searchFocus,
                hintText: worlds
                    ? tr('Search worlds', '搜索世界')
                    : tr('Search servers', '搜索服务器'),
                onChanged: (text) => updateCatalog(() {
                  list.query = text;
                  list.anchor = null;
                  if (scroll.hasClients) scroll.jumpTo(0);
                }),
                onSubmitted: () {
                  if (chosen != null) choose(chosen);
                },
              ),
            ),
            IconButton(
              key: ValueKey(loadingCatalog),
              tooltip: tr('Refresh', '刷新'),
              icon: loadingCatalog
                  ? const ActivityIndicator()
                  : const GlyphIcon(_refreshIcon, size: 18),
              onPressed: loadingCatalog
                  ? null
                  : () => loadCatalog(rescan: worlds),
            ),
          ],
        ),
        if (names.length > 1 || list.filter != null)
          PopupAnchor(
            targetBuilder: (open) => TextButton(
              onPressed: open,
              child: Row(
                children: [
                  Expanded(
                    child: Text(
                      names[list.filter] ?? all,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                    ),
                  ),
                  const GlyphIcon(Glyphs.chevronDown, size: 14),
                ],
              ),
            ),
            popupBuilder: (_) => PopupMenu(
              items: [
                for (final option in <String?, String>{
                  null: all,
                  ...names,
                }.entries)
                  PopupMenuItem(
                    label: option.value,
                    checked: option.key == list.filter,
                    onPressed: () => updateCatalog(() {
                      list.filter = option.key;
                      list.anchor = null;
                      if (scroll.hasClients) scroll.jumpTo(0);
                    }),
                  ),
              ],
            ),
          ),
        if (catalogError != null)
          Text(
            catalogError!,
            maxLines: 3,
            overflow: TextOverflow.ellipsis,
            style: TextStyle(color: context.colorScheme.error),
          ),
        Expanded(
          child: visible.isEmpty
              ? Center(
                  child: Text(
                    rows.isNotEmpty
                        ? tr('No matches', '没有匹配结果')
                        : worlds
                        ? tr('No worlds', '还没有世界')
                        : tr('No servers', '还没有服务器'),
                  ),
                )
              : _ResourceRows(
                  key: ValueKey(section),
                  list: list,
                  scroll: scroll,
                  ids: visible.map(id).toList(growable: false),
                  builder: (context, index) {
                    final item = visible[index];
                    final selected = item == chosen && !compact;
                    return Padding(
                      padding: const EdgeInsets.only(bottom: 6),
                      child: Card(
                        isSelected: selected,
                        fill: selected
                            ? context.colorScheme.primary.withValues(alpha: .16)
                            : null,
                        onPressed: () => choose(item),
                        child: ListRow(
                          leading: icon(item),
                          title: Text(
                            title(item),
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                          ),
                          subtitle: Text(
                            subtitle(item),
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                          ),
                        ),
                      ),
                    );
                  },
                ),
        ),
        if (worlds && names.isNotEmpty)
          TextButton(
            onPressed: () => restoreBackup(names),
            child: Text(tr('Restore backup…', '恢复备份…')),
          )
        else if (!worlds)
          FilledButton(
            onPressed: () => editServer(names),
            child: Text(tr('Add Server', '添加服务器')),
          ),
      ],
    );
    if (compact) return side;
    return Row(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: 20,
      children: [
        SizedBox(width: 250, child: side),
        Expanded(
          child: chosen == null ? const SizedBox.shrink() : detail(chosen),
        ),
      ],
    );
  }
}

class _WorldIcon extends StatelessWidget {
  const _WorldIcon(this.path);
  final String? path;
  @override
  Widget build(BuildContext context) {
    const fallback = InstanceIcon('grass');
    if (path == null) return fallback;
    return ClipRRect(
      borderRadius: BorderRadius.circular(6),
      child: Image.file(
        File(path!),
        width: 36,
        height: 36,
        cacheWidth: 64,
        fit: BoxFit.cover,
        filterQuality: FilterQuality.none,
        errorBuilder: (_, _, _) => fallback,
      ),
    );
  }
}

class _ResourceRows extends StatefulWidget {
  const _ResourceRows({
    super.key,
    required this.list,
    required this.ids,
    required this.builder,
    required this.scroll,
  });
  final ResourceListState list;
  final List<String> ids;
  final IndexedWidgetBuilder builder;
  final ScrollController scroll;
  @override
  State<_ResourceRows> createState() => _ResourceRowsState();
}

class _ResourceRowsState extends State<_ResourceRows> {
  double get extent => 36 + MediaQuery.textScalerOf(context).scale(32);
  @override
  void initState() {
    super.initState();
    restore();
  }

  @override
  void didUpdateWidget(_ResourceRows oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!listEquals(widget.ids, oldWidget.ids)) restore();
  }

  void restore() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || !widget.scroll.hasClients) return;
      final anchor = widget.list.anchor;
      final index = widget.ids.indexOf(
        anchor?.id ?? widget.list.selection.firstOrNull ?? '',
      );
      if (index < 0) return;
      final pos = widget.scroll.position;
      final offset = index * extent + (anchor?.offset ?? 0);
      widget.scroll.jumpTo(offset.clamp(0.0, pos.maxScrollExtent));
    });
  }

  @override
  Widget build(BuildContext context) =>
      NotificationListener<ScrollUpdateNotification>(
        onNotification: (event) {
          final pixels = event.metrics.pixels.clamp(
            0.0,
            event.metrics.maxScrollExtent,
          );
          final index = (pixels / extent).floor().clamp(
            0,
            widget.ids.length - 1,
          );
          widget.list.anchor = (
            id: widget.ids[index],
            offset: pixels - index * extent,
          );
          return false;
        },
        child: ListView.builder(
          controller: widget.scroll,
          itemCount: widget.ids.length,
          itemExtent: extent,
          itemBuilder: widget.builder,
        ),
      );
}
