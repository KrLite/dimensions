import 'dart:async';

import 'package:flutter/services.dart' show PlatformException;
import 'package:flutter/widgets.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge.dart'
    show AnyhowException;
import 'package:prism_ui/icons/icons.dart';
import 'package:url_launcher/url_launcher.dart';
import 'package:prism_ui/prism_ui.dart';

import 'motion.dart';

import 'app_theme.dart';
import 'download_manager.dart';
import 'empty_state.dart';
import 'file_dialogs.dart';
import 'game_tags.dart';
import 'pack_catalog.dart';
import 'filtered_list.dart';
import 'identity.dart';
import 'pack_controls.dart';
import 'pack_filter_menu.dart';
import 'pack_results.dart';
import 'pending_writes.dart';
import 'selection.dart';
import 'src/rust/api.dart';
import 'strings.dart';
import 'tabler.dart';

typedef SubmitPack = void Function(PackInstall request, Rect source);

Future<Instance?> importPack(
  BuildContext context,
  bool preview,
  SubmitPack submit,
) async {
  final XFile? file;
  try {
    file = await openFile(
      acceptedTypeGroups: [
        XTypeGroup(
          label: t.modpacks.modpack,
          extensions: const ['mrpack', 'zip'],
        ),
      ],
    );
  } on PlatformException {
    if (!context.mounted) return null;
    return showAppDialog<Instance>(
      context: context,
      child: _ImportError(t.modpacks.filePickerFailed),
    );
  }
  if (file == null || !context.mounted) return null;
  return showAppDialog<Instance>(
    context: context,
    dismissible: false,
    child: _PackDialog(path: file.path, preview: preview, submit: submit),
  );
}

Widget _packPanel(BuildContext context, Widget child) => Center(
  widthFactor: 1,
  heightFactor: 1,
  child: Padding(
    padding: const EdgeInsets.all(24),
    child: ConstrainedBox(
      constraints: const BoxConstraints(maxWidth: 540, maxHeight: 740),
      child: Surface(
        color: context.surfaceLevel.colorOf(context.colorScheme),
        shape: AppShape.all(AppCorner.alert),
        child: Padding(padding: const EdgeInsets.all(20), child: child),
      ),
    ),
  ),
);

class PackBrowser extends StatefulWidget {
  const PackBrowser({
    super.key,
    required this.preview,
    required this.curseforge,
    required this.onBack,
    required this.custom,
    required this.submit,
    required this.catalog,
  });
  final SubmitPack submit;
  final PackCatalog catalog;
  // Keep a single CreationSheet mounted across both creation paths.
  final CreationSheet? custom;
  final bool preview, curseforge;
  final VoidCallback onBack;
  @override
  State<PackBrowser> createState() => _PackBrowserState();
}

class _PackBrowserState extends State<PackBrowser> {
  String get provider => widget.curseforge ? 'CurseForge' : 'Modrinth';
  final query = TextEditingController();
  final scroll = ScrollController();
  final versionScroll = ScrollController();
  (bool, bool) get source => (widget.preview, widget.curseforge);
  int? nextOffset;
  bool stale = false;
  List<PackProject> projects = const [];
  PackSort sort = PackSort.relevance;
  PackFilterSelection tags = PackFilterSelection();
  PackFilterOptions? categories;
  PackRelease? selectedRelease;
  VoidCallback? retry;
  bool downloading = false;
  PackProject? project;
  PackProject? preview;
  List<PackRelease> releases = const [];
  String? path;
  ArchiveTransfer? archiveTransfer;
  Timer? debounce;
  int request = 0;
  String? activity;
  String? error;

  bool installing = false;

  @override
  void didUpdateWidget(PackBrowser oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.custom != null && widget.custom == null) {
      query.clear();
      categories = null;
      tags = PackFilterSelection();
      sort = widget.curseforge ? PackSort.featured : PackSort.relevance;
      projects = const [];
      preview = null;
      search();
    }
  }

  @override
  void dispose() {
    debounce?.cancel();
    cancelArchive();
    query.dispose();
    scroll.dispose();
    versionScroll.dispose();
    super.dispose();
  }

  Future<void> load<T>(
    String label,
    Future<T> Function() task,
    ValueChanged<T> apply,
    VoidCallback onRetry,
  ) async {
    final current = ++request;
    setState(() {
      activity = label;
      error = null;
      retry = null;
    });
    final T result;
    try {
      result = await task();
    } on Object catch (e) {
      if (e is! String && e is! AnyhowException) rethrow;
      if (!mounted || current != request) return;
      setState(() {
        activity = null;
        downloading = false;
        error = _packError(provider, e);
        retry = onRetry;
      });
      return;
    }
    if (!mounted || current != request) return;
    setState(() {
      activity = null;
      downloading = false;
      apply(result);
    });
  }

  void changeQuery(String _) {
    debounce?.cancel();
    setState(() {
      request++;
      stale = true;
      activity = error = null;
      retry = null;
      debounce = Timer(const Duration(milliseconds: 300), search);
    });
  }

  Future<PackFilterOptions> filters() async {
    if (categories case final data?) return data;
    final key = source;
    final list = await widget.catalog.filters.get(
      key,
      () => modpackFilters(preview: key.$1, curseforge: key.$2),
    );
    if (mounted && source == key) categories = list;
    return list;
  }

  Future<PackDetails> describe(String id) => widget.catalog.descriptions.get(
    (source, id),
    () => modpackDetails(
      preview: widget.preview,
      curseforge: widget.curseforge,
      project: id,
    ),
  );

  void search() {
    debounce?.cancel();
    if (project != null || widget.custom != null) return;
    loadPage(reset: true);
  }

  void loadPage({bool reset = false}) {
    if (!reset && (stale || activity != null)) return;
    if (reset) stale = true;
    final start = reset ? 0 : nextOffset;
    if (start == null) return;
    final cf = widget.curseforge;
    final text = query.text.trim();
    final order = sort.key;
    final picked = tags;
    final key = (
      source,
      text,
      start,
      order,
      picked.openSource,
      (picked.categories.toList()..sort()).join(','),
      (picked.loaders.toList()..sort()).join(','),
      (picked.versions.toList()..sort()).join(','),
    );
    load(
      t.modpacks.searchingProvider(provider: provider),
      () => widget.catalog.pages.get(key, () async {
        if (cf && !await curseforgeConfigured()) {
          throw t.modpacks.curseForgeNotConfigured;
        }
        return searchModpacks(
          query: text,
          offset: start,
          preview: widget.preview,
          curseforge: cf,
          sort: order,
          tags: picked.categories.toList(),
          loaders: picked.loaders.toList(),
          versions: picked.versions.toList(),
          releaseTypes: const [],
          openSource: picked.openSource,
        );
      }),
      (page) {
        final unique = {
          if (!reset)
            for (final item in projects) item.id: item,
          for (final item in page.projects) item.id: item,
        };
        projects = unique.values.toList(growable: false);
        preview = unique[preview?.id] ?? projects.firstOrNull;
        nextOffset = page.nextOffset;
        stale = false;
        if (projects.isEmpty && nextOffset != null) scheduleMicrotask(loadPage);
      },
      () => loadPage(reset: reset),
    );
  }

  void versions(PackProject item) {
    selectedRelease = null;
    releases = const [];
    project = item;
    load(
      t.common.loadingVersions,
      () => widget.catalog.versions.get(
        (source, item.id),
        () => widget.curseforge
            ? curseforgeReleases(
                kind: 'modpack',
                project: item.id,
                preview: widget.preview,
              )
            : packReleases(project: item.id, preview: widget.preview),
      ),
      (items) {
        final selectedLoaders =
            categories?.loaders
                .where((e) => tags.loaders.contains(e.id))
                .map((e) => e.name.toLowerCase())
                .toSet() ??
            const <String>{};
        releases = items
            .where(
              (r) =>
                  (tags.versions.isEmpty ||
                      r.games.any(tags.versions.contains)) &&
                  (selectedLoaders.isEmpty ||
                      r.loaders.any(
                        (loader) =>
                            selectedLoaders.contains(loader.toLowerCase()),
                      )),
            )
            .toList(growable: false);
      },
      () => versions(item),
    );
  }

  void revisit(int index) {
    debounce?.cancel();
    cancelArchive();
    setState(() {
      request++;
      path = null;
      if (index < 2) {
        project = null;
        releases = const [];
        selectedRelease = null;
      }
      activity = error = null;
      retry = null;
      downloading = false;
    });
    if (index == 0) widget.onBack();
  }

  void cancelArchive() {
    final transfer = archiveTransfer;
    archiveTransfer = null;
    transfer?.cancel();
  }

  void download(PackRelease release) {
    if (activity != null) return;
    cancelArchive();
    downloading = true;
    final events = widget.curseforge
        ? fetchCurseforge(
            kind: 'modpack',
            preview: widget.preview,
            project: project!.id,
            version: release.id,
          )
        : fetchPack(
            preview: widget.preview,
            project: project!.id,
            version: release.id,
          );
    final transfer = ArchiveTransfer(
      events,
      preview: widget.preview,
      cancel: (preview, id) =>
          cancelOperation(preview: preview, operationId: id),
    );
    archiveTransfer = transfer;
    load(
      t.modpacks.downloadingModpack,
      () async {
        try {
          return await transfer.result;
        } finally {
          if (identical(archiveTransfer, transfer)) archiveTransfer = null;
        }
      },
      (file) => path = file,
      () => download(release),
    );
  }

  Future<void> openLink(String value) async {
    final ticket = request;
    final uri = Uri.tryParse(value);
    try {
      if (uri != null &&
          uri.scheme == 'https' &&
          uri.host.isNotEmpty &&
          uri.userInfo.isEmpty &&
          await launchUrl(uri, mode: LaunchMode.externalApplication)) {
        return;
      }
    } on PlatformException {
      // The desktop has no handler for HTTPS links.
    }
    if (!mounted || ticket != request) return;
    setState(() {
      error = t.modpacks.browserOpenFailed;
      retry = () => openLink(value);
    });
  }

  @override
  Widget build(BuildContext context) {
    if (widget.custom case final custom?) return custom;
    final item = project;
    return CreationSheet(
      step: path != null
          ? 3
          : item != null
          ? 2
          : 1,
      labels: [
        t.common.newInstance,
        provider,
        t.modpacks.packVersion,
        t.common.instanceDetails,
      ],
      wide: item == null,
      tall: path != null,
      busy: installing,
      onBack: revisit,
      child: path != null
          ? _PackDialog(
              path: path!,
              preview: widget.preview,
              iconUrl: item?.iconUrl,
              submit: widget.submit,
              onInstalling: (value) => setState(() => installing = value),
              onBack: () => revisit(2),
            )
          : _PackFeedback(
              error: error,
              retry: retry,
              close: () => setState(() => error = null),
              child: Column(
                spacing: 12,
                children: [
                  if (item != null)
                    Align(
                      alignment: Alignment.centerLeft,
                      child: Text(
                        item.title,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: AppTextStyle.headline.of(context),
                      ),
                    ),
                  Expanded(child: item == null ? results() : versionList()),
                  CreationActions(
                    back: () => revisit(item == null ? 0 : 1),
                    search: item == null
                        ? PackControls(
                            curseforge: widget.curseforge,
                            sort: sort,
                            tags: tags,
                            categories: filters,
                            onSort: (choice) {
                              sort = choice;
                              search();
                            },
                            onTags: (picked) {
                              final changed = !tags.sameQuery(picked);
                              setState(() => tags = picked);
                              if (changed) search();
                            },
                            search: SearchField(
                              controller: query,
                              autofocus: true,
                              autocorrect: false,
                              hintText: t.modpacks.searchModpacks(
                                provider: provider,
                              ),
                              height: 40,
                              fill: context.colorScheme.surfaceContainerHigh,
                              onChanged: changeQuery,
                              onSubmitted: search,
                            ),
                          )
                        : channelPicker(),
                    next: item == null
                        ? FilledButton(
                            key: ValueKey(('choose', canChoose)),
                            onPressed: canChoose
                                ? () => versions(preview!)
                                : null,
                            child: Text(t.modpacks.chooseVersion),
                          )
                        : FilledButton(
                            key: ValueKey(('download', canDownload)),
                            onPressed: canDownload
                                ? () => download(selectedRelease!)
                                : null,
                            child: Text(
                              downloading
                                  ? t.modpacks.downloading
                                  : t.modpacks.download,
                            ),
                          ),
                  ),
                ],
              ),
            ),
    );
  }

  bool get canChoose =>
      !stale &&
      preview != null &&
      activity == null &&
      debounce?.isActive != true;
  bool get canDownload => selectedRelease != null && activity == null;

  Widget status(String empty) {
    if (error != null || debounce?.isActive == true) {
      return const SizedBox.shrink();
    }
    if (retry != null) {
      return Center(
        child: TextButton(onPressed: retry, child: Text(t.common.retry)),
      );
    }
    final loading = activity;
    if (loading == null) {
      return EmptyState(
        empty,
        icon: preview == null ? Tabler.search : Tabler.box,
      );
    }
    return Center(
      child: Column(
        mainAxisSize: MainAxisSize.min,
        spacing: 8,
        children: [
          const AppActivity(size: 20),
          Semantics(
            liveRegion: true,
            child: Text(loading, style: context.listSubtitleStyle),
          ),
        ],
      ),
    );
  }

  Widget results() {
    final selected = preview;
    if (selected == null || (stale && retry != null)) {
      return status(t.modpacks.noMatchingModpacks);
    }
    return Stack(
      fit: StackFit.expand,
      children: [
        PackResults(
          key: PageStorageKey(provider),
          projects: projects,
          selected: selected,
          scroll: scroll,
          details: describe,
          preview: widget.preview,
          curseforge: widget.curseforge,
          choose: (item) => setState(() => preview = item),
          open: openLink,
          footer: !stale && nextOffset != null
              ? TextButton(
                  key: ValueKey(activity == null),
                  onPressed: activity == null ? loadPage : null,
                  child: Text(t.modpacks.loadMore),
                )
              : null,
        ),
        if (activity case final label?)
          Positioned(top: 0, left: 0, right: 0, child: PackProgress(label)),
      ],
    );
  }

  Widget channelPicker() {
    final channels = tags.releaseTypes;
    final label = channels.isEmpty
        ? t.modpacks.allChannels
        : channels.map(channelLabel).join(', ');
    void change(String? type) => setState(() {
      if (type == null) {
        channels.clear();
      } else if (!channels.add(type)) {
        channels.remove(type);
      }
      final selected = selectedRelease;
      if (selected != null &&
          channels.isNotEmpty &&
          !channels.contains(selected.releaseType)) {
        selectedRelease = null;
        error = null;
        retry = null;
      }
    });
    return Align(
      alignment: Alignment.centerLeft,
      child: appPopup(
        context: context,
        label: label,
        bare: true,
        placement: PopupPlacement.overAnchorStart,
        targetBuilder: (open) => ChoiceSurface(
          shape: AppShape.md,
          fill: context.colorScheme.surfaceContainerHigh,
          padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 9),
          onPressed: downloading ? null : open,
          child: Row(
            mainAxisSize: MainAxisSize.min,
            spacing: 6,
            children: [
              Flexible(
                child: Text(
                  label,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                ),
              ),
              const GlyphIcon(Tabler.chevronDown, size: 16),
            ],
          ),
        ),
        popupBuilder: (_) => PopupMenu(
          items: [
            PopupMenuItem(
              label: t.modpacks.allChannels,
              checked: channels.isEmpty,
              onPressed: () => change(null),
            ),
            for (final (index, type) in const [
              'release',
              'beta',
              'alpha',
            ].indexed)
              PopupMenuItem(
                section: index == 0 ? const PopupMenuSection() : null,
                label: channelLabel(type),
                checked: channels.contains(type),
                onPressed: () => change(type),
              ),
          ],
        ),
      ),
    );
  }

  Widget versionList() {
    final channels = tags.releaseTypes;
    final releases = channels.isEmpty
        ? this.releases
        : this.releases
              .where((r) => channels.contains(r.releaseType))
              .toList(growable: false);
    final selectedId = selectedRelease?.id;
    return FilteredList<PackRelease>(
      key: PageStorageKey(('versions', project!.id)),
      items: releases,
      id: (release) => release.id,
      scroll: versionScroll,
      extent: 70,
      empty: releases.isEmpty ? status(t.modpacks.noVersionsAvailable) : null,
      row: (release) {
        final selected = selectedId == release.id;
        final name = release.name.isEmpty ? release.number : release.name;
        final colors = context.colorScheme;
        return Center(
          child: SelectionSurface(
            selected: selected,
            height: 64,
            corner: 12,
            onPressed: () => setState(() {
              if (!downloading) {
                selectedRelease = release;
                error = null;
                retry = null;
              }
            }),
            padding: const EdgeInsets.symmetric(horizontal: 18),
            child: SizedBox(
              height: 64,
              child: Row(
                spacing: 10,
                children: [
                  Expanded(
                    child: Column(
                      mainAxisAlignment: MainAxisAlignment.center,
                      crossAxisAlignment: CrossAxisAlignment.start,
                      spacing: 3,
                      children: [
                        Tooltip(
                          message: name,
                          child: Text(
                            name,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: context.listTitleStyle.copyWith(
                              color: selected
                                  ? colors.onPrimaryContainer
                                  : colors.onSurface,
                            ),
                          ),
                        ),
                        GameTags(
                          games: release.games,
                          loaders: release.loaders,
                          releaseType: release.releaseType,
                        ),
                      ],
                    ),
                  ),
                  SelectionFade(
                    visible: selected,
                    child: GlyphIcon(
                      Tabler.check,
                      size: 22,
                      color: colors.onPrimaryContainer,
                    ),
                  ),
                ],
              ),
            ),
          ),
        );
      },
    );
  }
}

String _packError(String provider, Object e) {
  final message = e is AnyhowException ? e.message : e.toString();
  if (message.contains('Modpack file read timed out')) {
    return t.modpacks.downloadStalled(provider: provider);
  }
  if (message.contains('response read failed') && message.contains('timeout') ||
      message.contains('response timed out')) {
    return t.modpacks.responseTimeout(provider: provider);
  }
  if (message.contains('connection timed out')) {
    return t.modpacks.connectionTimeout(provider: provider);
  }
  if (message.contains('Could not reach')) {
    return t.modpacks.providerUnreachable(provider: provider);
  }
  return message;
}

class _PackFeedback extends StatelessWidget {
  const _PackFeedback({
    required this.error,
    required this.close,
    required this.child,
    this.retry,
  });
  final String? error;
  final VoidCallback close;
  final VoidCallback? retry;
  final Widget child;
  @override
  Widget build(BuildContext context) => Stack(
    children: [
      child,
      Positioned(
        bottom: 56,
        left: 0,
        right: 0,
        child: SelectionSwitcher(
          child: error == null
              ? const SizedBox.shrink()
              : ErrorPalette(
                  child: Card(
                    inert: true,
                    isError: true,
                    child: ListRow(
                      title: Semantics(
                        liveRegion: true,
                        child: Tooltip(
                          message: error!,
                          child: Text(
                            error!,
                            maxLines: 3,
                            overflow: TextOverflow.ellipsis,
                          ),
                        ),
                      ),
                      trailing: Row(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          if (retry != null)
                            TextButton(
                              onPressed: retry,
                              child: Text(t.common.retry),
                            ),
                          IconButton(
                            icon: GlyphIcon(
                              Tabler.x,
                              color: context.colorScheme.onErrorContainer,
                              size: 17,
                            ),
                            tooltip: t.modpacks.dismissNotice,
                            onPressed: close,
                          ),
                        ],
                      ),
                    ),
                  ),
                ),
        ),
      ),
    ],
  );
}

class _ImportError extends StatelessWidget {
  const _ImportError(this.message);
  final String message;

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: t.modpacks.cannotImportModpack,
    actions: [
      TextButton(
        onPressed: () => Navigator.pop(context),
        child: Text(t.common.close),
      ),
    ],
    child: Text(message),
  );
}

class _PackDialog extends StatefulWidget {
  const _PackDialog({
    required this.path,
    required this.preview,
    required this.submit,
    this.iconUrl,
    this.onInstalling,
    this.onBack,
  });
  final SubmitPack submit;
  final ValueChanged<bool>? onInstalling;
  final VoidCallback? onBack;
  final String path;
  final String? iconUrl;
  final bool preview;

  @override
  State<_PackDialog> createState() => _PackDialogState();
}

class _PackDraft extends InstanceDraft {
  _PackDraft(this.iconUrl);
  String? iconUrl;

  // Even choosing the default grass block explicitly replaces the pack artwork.
  @override
  set preset(String? value) {
    super.preset = value;
    iconUrl = null;
  }
}

class _PackDialogState extends State<_PackDialog> {
  late final draft = _PackDraft(widget.iconUrl);
  TextEditingController get name => draft.name;
  final selected = <String>{};
  PackReview? review;
  final submitButton = GlobalKey();
  String? error;
  bool submitting = false;

  @override
  void initState() {
    super.initState();
    inspect();
  }

  @override
  void dispose() {
    draft.dispose();
    super.dispose();
  }

  Future<void> inspect() async {
    if (error != null) setState(() => error = null);
    try {
      final pack = await inspectPack(path: widget.path);
      if (!mounted) return;
      name.text = pack.name;
      setState(() => review = pack);
    } on Object catch (e) {
      if (e is! String && e is! AnyhowException) rethrow;
      if (!mounted) return;
      setState(() => error = e is AnyhowException ? e.message : e.toString());
    }
  }

  Future<void> install() => pendingWrites.run(() async {
    final instanceName = name.text.trim();
    if (submitting || instanceName.isEmpty) return;
    setState(() {
      submitting = true;
      error = null;
    });
    widget.onInstalling?.call(true);
    try {
      final request = PackInstall(
        path: widget.path,
        digest: review!.digest,
        name: instanceName,
        group: draft.group.text.trim(),
        selected: selected,
        icon: await draft.resolveIcon(widget.preview),
        iconUrl: draft.iconUrl,
      );
      if (!mounted) return;
      final box = submitButton.currentContext?.findRenderObject() as RenderBox?;
      widget.submit(
        request,
        box == null ? Rect.zero : box.localToGlobal(Offset.zero) & box.size,
      );
      Navigator.pop(context);
    } on Object catch (e) {
      if (e is! String && e is! AnyhowException) rethrow;
      if (!mounted) return;
      widget.onInstalling?.call(false);
      setState(() {
        submitting = false;
        error = e is AnyhowException ? e.message : e.toString();
      });
    }
  });

  @override
  Widget build(BuildContext context) {
    final pack = review;
    final embedded = widget.onBack != null;
    final back = widget.onBack ?? () => Navigator.pop(context);
    final content = _PackFeedback(
      error: error,
      close: () {
        if (pack == null) {
          back();
        } else {
          setState(() => error = null);
        }
      },
      retry: pack == null ? inspect : install,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: 12,
        children: [
          if (!embedded)
            Text(
              t.modpacks.importModpack,
              style: AppTextStyle.headline.of(context),
            ),
          if (pack == null)
            SizedBox(
              height: 158,
              child: error == null
                  ? Center(
                      child: AppActivity(
                        semanticLabel: t.modpacks.readingModpack,
                      ),
                    )
                  : null,
            )
          else
            Flexible(
              child: AbsorbPointer(
                absorbing: submitting,
                child: ExcludeFocus(
                  excluding: submitting,
                  child: PackContents(
                    pack: pack,
                    draft: draft,
                    selected: selected,
                    preview: widget.preview,
                  ),
                ),
              ),
            ),
          Row(
            mainAxisAlignment: MainAxisAlignment.end,
            spacing: 8,
            children: [
              TextButton(
                key: ValueKey(('back', submitting)),
                onPressed: submitting ? null : back,
                child: Text(embedded ? t.instances.previous : t.common.cancel),
              ),
              if (pack != null)
                ValueListenableBuilder(
                  key: submitButton,
                  valueListenable: name,
                  builder: (_, value, _) {
                    final enabled = !submitting && value.text.trim().isNotEmpty;
                    return FilledButton(
                      key: ValueKey(enabled),
                      onPressed: enabled ? install : null,
                      child: Text(t.modpacks.download),
                    );
                  },
                ),
            ],
          ),
        ],
      ),
    );
    if (embedded) return content;
    return PopScope<Instance>(
      canPop: !submitting,
      child: CreationKeys(child: _packPanel(context, content)),
    );
  }
}

class PackContents extends StatefulWidget {
  const PackContents({
    super.key,
    required this.pack,
    required this.draft,
    required this.selected,
    required this.preview,
  });
  final PackReview pack;
  final InstanceDraft draft;
  final Set<String> selected;
  final bool preview;
  @override
  State<PackContents> createState() => _PackContentsState();
}

class _PackContentsState extends State<PackContents> {
  Set<String> get selected => widget.selected;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) {
      final pack = widget.pack;
      final height = constraints.maxHeight;
      // Reserve an independently scrollable manifest even at the minimum window
      // size. The form itself only scrolls for unusually large type or tiny windows.
      final reserved = (height * .27).clamp(68.0, 170.0);
      final formHeight = (height - reserved - 12).clamp(0.0, 400.0);
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: 12,
        children: [
          ConstrainedBox(
            constraints: BoxConstraints(maxHeight: formHeight),
            child: CreationViewport(
              child: InstanceIdentity(
                draft: widget.draft,
                preview: widget.preview,
                iconHeight: (formHeight - 200).clamp(70.0, 182.0),
              ),
            ),
          ),
          Expanded(
            child: FadedScroll(
              child: CustomScrollView(
                primary: false,
                slivers: [
                  SliverToBoxAdapter(
                    child: Padding(
                      padding: const EdgeInsets.only(top: 12),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        spacing: 10,
                        children: [
                          Text('Minecraft ${pack.version} (${pack.loader})'),
                          Text(t.modpacks.installWarning),
                        ],
                      ),
                    ),
                  ),
                  ...files(
                    t.modpacks.optionalFiles,
                    pack.optional,
                    optional: true,
                  ),
                  ...files(t.modpacks.requiredFiles, pack.requiredFiles),
                  ...files(t.modpacks.includedFiles, pack.overrides),
                  const SliverToBoxAdapter(child: SizedBox(height: 12)),
                ],
              ),
            ),
          ),
        ],
      );
    },
  );

  Iterable<Widget> files(
    String label,
    List<String> paths, {
    bool optional = false,
  }) sync* {
    if (paths.isEmpty) return;
    yield SliverToBoxAdapter(
      child: Padding(
        padding: const EdgeInsets.only(top: 20, bottom: 4),
        child: Text('$label (${paths.length})', style: AppTextStyle.emphasis),
      ),
    );
    yield SliverList.builder(
      itemCount: paths.length,
      itemBuilder: (context, index) {
        final path = paths[index];
        final text = Padding(
          padding: const EdgeInsets.symmetric(vertical: 6),
          child: Text(path),
        );
        if (!optional) return text;
        final checked = selected.contains(path);
        void toggle() => setState(() {
          if (checked) {
            selected.remove(path);
          } else {
            selected.add(path);
          }
        });
        return MergeSemantics(
          child: PressRegion(
            onTap: toggle,
            overlay: PressRegion.pressOverlay,
            shape: AppShape.all(AppCorner.sm),
            child: Row(
              children: [
                Expanded(child: text),
                ExcludeFocus(
                  child: Checkbox(value: checked, onChanged: (_) => toggle()),
                ),
              ],
            ),
          ),
        );
      },
    );
  }
}
