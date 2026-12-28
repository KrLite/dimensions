import 'dart:async';

import 'package:file_selector/file_selector.dart';
import 'package:flutter/services.dart' show PlatformException;
import 'package:flutter/widgets.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge.dart'
    show AnyhowException;
import 'package:prism_ui/icons/icons.dart';
import 'package:url_launcher/url_launcher.dart';
import 'package:prism_ui/prism_ui.dart';

import 'filtered_list.dart';
import 'identity.dart';
import 'pack_controls.dart';
import 'pack_filter_menu.dart';
import 'pack_results.dart';
import 'src/rust/api.dart';
import 'strings.dart';

Future<Instance?> importPack(BuildContext context, bool preview) async {
  final XFile? file;
  try {
    file = await openFile(
      acceptedTypeGroups: [
        XTypeGroup(
          label: tr('Modpack', '整合包'),
          extensions: const ['mrpack', 'zip'],
        ),
      ],
    );
  } on PlatformException {
    if (!context.mounted) return null;
    return showFloatingDialog<Instance>(
      context: context,
      child: _ImportError(tr('Could not open the file picker.', '无法打开文件选择器。')),
    );
  }
  if (file == null || !context.mounted) return null;
  return showFloatingDialog<Instance>(
    context: context,
    dismissible: false,
    child: _PackDialog(path: file.path, preview: preview),
  );
}

Widget _packPanel(BuildContext context, Widget child) => Center(
  widthFactor: 1,
  heightFactor: 1,
  child: Padding(
    padding: const EdgeInsets.all(24),
    child: ConstrainedBox(
      constraints: const BoxConstraints(maxWidth: 540, maxHeight: 560),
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
  });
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
  final details = <String, PackDetails>{};
  int offset = 0;
  bool stale = false;
  List<PackProject> projects = const [];
  PackSort sort = PackSort.relevance;
  PackFilterSelection tags = PackFilterSelection();
  PackFilterOptions? categories;
  PackRelease? selectedRelease;
  VoidCallback? retry;
  bool downloading = false;
  bool more = false;
  PackProject? project;
  PackProject? preview;
  List<PackRelease> releases = const [];
  String? path;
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
      details.clear();
      sort = widget.curseforge ? PackSort.featured : PackSort.relevance;
      projects = const [];
      preview = null;
      search();
    }
  }

  @override
  void dispose() {
    debounce?.cancel();
    query.dispose();
    scroll.dispose();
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
      activity = error = null;
      debounce = Timer(const Duration(milliseconds: 300), search);
    });
  }

  Future<PackFilterOptions> filters() async {
    if (categories case final data?) return data;
    final source = widget.curseforge;
    final list = await modpackFilters(
      preview: widget.preview,
      curseforge: source,
    );
    if (mounted && widget.curseforge == source) categories = list;
    return list;
  }

  Future<PackDetails> describe(String id) async {
    if (details[id] case final data?) return data;
    final source = widget.curseforge;
    final result = await modpackDetails(
      preview: widget.preview,
      curseforge: source,
      project: id,
    );
    if (mounted && source == widget.curseforge) {
      if (details.length >= 12) details.remove(details.keys.first);
      details[id] = result;
    }
    return result;
  }

  void search() {
    debounce?.cancel();
    if (project != null || widget.custom != null) return;
    loadPage(reset: true);
  }

  void loadPage({bool reset = false}) {
    if (!reset && activity != null) return;
    if (reset) stale = true;
    final start = reset ? 0 : offset;
    final cf = widget.curseforge;
    final text = query.text.trim();
    final order = sort.key;
    final picked = tags;
    load(
      tr('Searching $provider', '正在搜索 $provider'),
      () async {
        if (cf && !await curseforgeConfigured()) {
          throw tr(
            'CurseForge is not configured. You can import a local ZIP.',
            '尚未配置 CurseForge，可导入本地 ZIP 整合包。',
          );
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
          releaseTypes: picked.releaseTypes.toList(),
          openSource: picked.openSource,
        );
      },
      (page) {
        final unique = {
          if (!reset)
            for (final item in projects) item.id: item,
          for (final item in page) item.id: item,
        };
        projects = unique.values.toList(growable: false);
        preview = unique[preview?.id] ?? projects.firstOrNull;
        offset = start + page.length;
        stale = false;
        more = page.length == 30;
      },
      () => loadPage(reset: reset),
    );
  }

  void versions(PackProject item) {
    selectedRelease = null;
    releases = const [];
    project = item;
    load(
      tr('Loading versions', '正在加载版本'),
      () => widget.curseforge
          ? curseforgeReleases(
              kind: 'modpack',
              project: item.id,
              preview: widget.preview,
            )
          : packReleases(project: item.id, preview: widget.preview),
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
                  (tags.releaseTypes.isEmpty ||
                      tags.releaseTypes.contains(r.releaseType)) &&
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

  void download(PackRelease release) {
    if (activity != null) return;
    downloading = true;
    load(
      tr('Downloading modpack', '正在下载整合包'),
      () => widget.curseforge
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
            ),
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
      error = tr('Could not open the browser.', '无法打开浏览器。');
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
        tr('New Instance', '新建实例'),
        provider,
        tr('Pack version', '整合包版本'),
        tr('Instance details', '实例信息'),
      ],
      wide: item == null,
      busy: installing,
      onBack: revisit,
      child: path != null
          ? _PackDialog(
              path: path!,
              preview: widget.preview,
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
                              tags = picked;
                              if (changed) search();
                            },
                            search: SearchField(
                              controller: query,
                              autofocus: true,
                              autocorrect: false,
                              hintText: tr(
                                'Search $provider modpacks',
                                '搜索 $provider 整合包',
                              ),
                              height: 40,
                              fill: context.colorScheme.surfaceContainerHigh,
                              onChanged: changeQuery,
                              onSubmitted: search,
                            ),
                          )
                        : null,
                    next: item == null
                        ? FilledButton(
                            key: ValueKey(('choose', canChoose)),
                            onPressed: canChoose
                                ? () => versions(preview!)
                                : null,
                            child: Text(tr('Choose Version', '选择版本')),
                          )
                        : FilledButton(
                            key: ValueKey(('download', canDownload)),
                            onPressed: canDownload
                                ? () => download(selectedRelease!)
                                : null,
                            child: Text(
                              downloading
                                  ? tr('Downloading…', '正在下载…')
                                  : tr('Download', '下载'),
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
        child: TextButton(onPressed: retry, child: Text(tr('Retry', '重试'))),
      );
    }
    return Center(
      child: Column(
        mainAxisSize: MainAxisSize.min,
        spacing: 8,
        children: [
          if (activity != null) const ActivityIndicator(size: 20),
          Semantics(
            liveRegion: true,
            child: Text(activity ?? empty, style: context.listSubtitleStyle),
          ),
        ],
      ),
    );
  }

  Widget results() {
    final selected = preview;
    if (selected == null || stale && activity == null) {
      return status(tr('No matching modpacks', '没有匹配的整合包'));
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
          curseforge: widget.curseforge,
          choose: (item) => setState(() => preview = item),
          open: openLink,
          footer: more
              ? TextButton(
                  key: ValueKey(activity == null),
                  onPressed: activity == null ? loadPage : null,
                  child: Text(tr('Load more', '加载更多')),
                )
              : null,
        ),
        if (activity != null)
          const Positioned(
            top: 0,
            left: 0,
            right: 0,
            child: LinearProgressIndicator(),
          ),
      ],
    );
  }

  Widget versionList() {
    final releases = this.releases;
    final selectedId = selectedRelease?.id;
    if (releases.isEmpty) return status(tr('No versions available', '暂无可用版本'));
    return FadedScroll(
      child: ListView.separated(
        key: PageStorageKey(('versions', project!.id)),
        padding: const EdgeInsets.symmetric(vertical: 10),
        itemCount: releases.length,
        separatorBuilder: (_, _) => const SizedBox(height: 6),
        itemBuilder: (context, index) {
          final release = releases[index];
          final selected = selectedId == release.id;
          final name = release.name.isEmpty ? release.number : release.name;
          final info = [
            if (!name.contains(release.number)) release.number,
            if (release.games.isNotEmpty)
              'Minecraft ${release.games.join(', ')}',
            ...release.loaders,
          ].join('  ');
          final colors = context.colorScheme;
          return SelectionSurface(
            selected: selected,
            height: 64,
            corner: 12,
            onPressed: () => setState(() {
              if (!downloading) {
                selectedRelease = release;
                error = null;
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
                        if (info.isNotEmpty)
                          Tooltip(
                            message: info,
                            child: Text(
                              info,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: context.listSubtitleStyle,
                            ),
                          ),
                      ],
                    ),
                  ),
                  AnimatedOpacity(
                    opacity: selected ? 1 : 0,
                    duration: context.motionDuration(
                      const Duration(milliseconds: 170),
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
        },
      ),
    );
  }
}

String _packError(String provider, Object e) {
  final message = e is AnyhowException ? e.message : e.toString();
  if (message.contains('Modpack file read timed out')) {
    return tr('The modpack download stalled.', '$provider 整合包下载中断，读取文件超时。');
  }
  if (message.contains('response read failed') && message.contains('timeout') ||
      message.contains('response timed out')) {
    return tr('$provider did not respond in time.', '$provider 响应超时。');
  }
  if (message.contains('connection timed out')) {
    return tr('Connection to $provider timed out.', '连接 $provider 超时。');
  }
  if (message.contains('Could not reach')) {
    return tr(
      'Could not reach $provider. Check your network or proxy.',
      '无法连接 $provider，请检查网络或下载代理。',
    );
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
        child: AnimatedSwitcher(
          duration: context.motionDuration(const Duration(milliseconds: 160)),
          child: error == null
              ? const SizedBox.shrink()
              : Card(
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
                            child: Text(tr('Retry', '重试')),
                          ),
                        IconButton(
                          icon: GlyphIcon(
                            Glyphs.close,
                            color: context.colorScheme.onErrorContainer,
                            size: 17,
                          ),
                          tooltip: tr('Dismiss', '关闭提示'),
                          onPressed: close,
                        ),
                      ],
                    ),
                  ),
                ),
        ),
      ),
    ],
  );
}

Widget _problem(BuildContext context, String message) => Semantics(
  liveRegion: true,
  child: Text(message, style: TextStyle(color: context.colorScheme.error)),
);

class _ImportError extends StatelessWidget {
  const _ImportError(this.message);
  final String message;

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: tr('Cannot Import Modpack', '无法导入整合包'),
    actions: [
      TextButton(
        onPressed: () => Navigator.pop(context),
        child: Text(tr('Close', '关闭')),
      ),
    ],
    child: Text(message),
  );
}

class _PackDialog extends StatefulWidget {
  const _PackDialog({
    required this.path,
    required this.preview,
    this.onInstalling,
    this.onBack,
  });
  final ValueChanged<bool>? onInstalling;
  final VoidCallback? onBack;
  final String path;
  final bool preview;

  @override
  State<_PackDialog> createState() => _PackDialogState();
}

class _PackDialogState extends State<_PackDialog> {
  final draft = InstanceDraft();
  TextEditingController get name => draft.name;
  final selected = <String>{};
  PackReview? review;
  PackEvent? progress;
  String? error;
  bool installing = false;
  bool cancelling = false;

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

  Future<void> install() async {
    final instanceName = name.text.trim();
    if (installing || instanceName.isEmpty) return;
    setState(() {
      installing = true;
      error = null;
      progress = null;
    });
    widget.onInstalling?.call(true);
    try {
      final events = installPack(
        preview: widget.preview,
        path: widget.path,
        digest: review!.digest,
        name: instanceName,
        icon: draft.icon,
        group: draft.group.text.trim(),
        selected: selected.toList(growable: false),
      );
      await for (final event in events) {
        if (!mounted) return;
        if (event.instance != null) {
          Navigator.pop(context, event.instance);
          return;
        }
        setState(() => progress = event);
      }
      // A cancelled install closes the stream without a final instance.
      if (mounted) Navigator.pop(context);
    } on Object catch (e) {
      if (e is! String && e is! AnyhowException) rethrow;
      if (!mounted) return;
      setState(() {
        installing = cancelling = false;
        error = e is AnyhowException ? e.message : e.toString();
      });
      widget.onInstalling?.call(false);
    }
  }

  Future<void> cancel() async {
    if (cancelling) return;
    setState(() {
      cancelling = true;
      error = null;
    });
    try {
      await cancelPack();
    } on Object catch (e) {
      if (e is! String && e is! AnyhowException) rethrow;
      if (!mounted || !cancelling) return;
      setState(() {
        cancelling = false;
        error = e is AnyhowException ? e.message : e.toString();
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final content = panel(context);
    return widget.onInstalling == null ? CreationKeys(child: content) : content;
  }

  Widget panel(BuildContext context) {
    final pack = review;
    final embedded = widget.onInstalling != null;
    if (pack == null && error != null) {
      return embedded
          ? Column(
              mainAxisSize: MainAxisSize.min,
              spacing: 12,
              children: [
                _problem(context, error!),
                CreationActions(back: widget.onBack),
              ],
            )
          : _ImportError(error!);
    }
    if (pack == null || installing) return progressDialog();

    final content = Column(
      mainAxisSize: MainAxisSize.min,
      spacing: 16,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Flexible(child: contents(pack)),
        ListenableBuilder(
          listenable: name,
          builder: (context, _) {
            final submit = name.text.trim().isEmpty ? null : install;
            final label = Text(tr('Install', '安装'));
            if (embedded) {
              return CreationActions(
                back: widget.onBack,
                next: FilledButton(
                  key: ValueKey(submit != null),
                  onPressed: submit,
                  child: label,
                ),
              );
            }
            return AlertActions(
              actions: [
                TextButton(
                  onPressed: () => Navigator.pop(context),
                  child: Text(tr('Cancel', '取消')),
                ),
                TextButton(
                  key: ValueKey(submit != null),
                  onPressed: submit,
                  child: label,
                ),
              ],
            );
          },
        ),
      ],
    );
    return embedded ? content : _packPanel(context, content);
  }

  Widget progressDialog() {
    final event = progress;
    if (widget.onInstalling != null) {
      return Column(
        mainAxisSize: MainAxisSize.min,
        spacing: 12,
        children: [
          LinearProgressIndicator(
            value: event != null && event.total > 0
                ? event.done / event.total
                : null,
          ),
          if (error != null) _problem(context, error!),
          if (installing)
            TextButton(
              onPressed: cancelling ? null : cancel,
              child: Text(tr('Cancel', '取消')),
            ),
        ],
      );
    }
    return PopScope<Instance>(
      canPop: !installing,
      child: AlertDialog(
        title: !installing
            ? tr('Reading Modpack', '正在读取整合包')
            : cancelling
            ? tr('Cancelling…', '正在取消…')
            : tr('Installing Modpack', '正在安装整合包'),
        actions: [
          TextButton(
            key: ValueKey(cancelling),
            onPressed: cancelling
                ? null
                : installing
                ? cancel
                : () => Navigator.pop(context),
            child: Text(tr('Cancel', '取消')),
          ),
        ],
        child: Column(
          mainAxisSize: MainAxisSize.min,
          spacing: 12,
          children: [
            if (event != null && event.total > 0) ...[
              LinearProgressIndicator(value: event.done / event.total),
              Text('${event.done} ${tr('of', '/')} ${event.total}'),
            ] else
              const LinearProgressIndicator(),
            if (error != null) _problem(context, error!),
          ],
        ),
      ),
    );
  }

  Widget contents(PackReview pack) => CustomScrollView(
    shrinkWrap: true,
    slivers: [
      SliverToBoxAdapter(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: 12,
          children: [
            if (widget.onInstalling == null)
              Text(
                tr('Import Modpack', '导入整合包'),
                style: AppTextStyle.headline.of(context),
              ),
            if (error != null) _problem(context, error!),
            InstanceIdentity(draft: draft, preview: widget.preview),
            Text('Minecraft ${pack.version} (${pack.loader})'),
            Text(
              tr(
                'Modpacks can run code on your computer. Only install packs you trust.',
                '整合包可以在你的电脑上运行代码。请只安装你信任的整合包。',
              ),
            ),
          ],
        ),
      ),
      ...files(tr('Optional files', '可选文件'), pack.optional, optional: true),
      ...files(tr('Required files', '必需文件'), pack.requiredFiles),
      ...files(tr('Included files', '内置文件'), pack.overrides),
    ],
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
