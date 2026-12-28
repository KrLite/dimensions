import 'dart:async';

import 'package:file_selector/file_selector.dart';
import 'package:flutter/services.dart' show PlatformException;
import 'package:flutter/widgets.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge.dart'
    show AnyhowException;
import 'package:prism_ui/prism_ui.dart';

import 'identity.dart';
import 'selection.dart';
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
  final projects = <PackProject>[];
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
      search();
    }
  }

  @override
  void dispose() {
    debounce?.cancel();
    query.dispose();
    super.dispose();
  }

  Future<void> load<T>(
    String label,
    Future<T> Function() task,
    ValueChanged<T> apply,
  ) async {
    final current = ++request;
    setState(() {
      activity = label;
      error = null;
    });
    final T result;
    try {
      result = await task();
    } on Object catch (e) {
      if (e is! String && e is! AnyhowException) rethrow;
      if (!mounted || current != request) return;
      setState(() {
        activity = null;
        error = e is AnyhowException ? e.message : e.toString();
      });
      return;
    }
    if (!mounted || current != request) return;
    setState(() {
      activity = null;
      apply(result);
    });
  }

  void changeQuery(String _) {
    debounce?.cancel();
    setState(() {
      request++;
      projects.clear();
      preview = null;
      more = false;
      activity = error = null;
      debounce = Timer(const Duration(milliseconds: 300), search);
    });
  }

  void search() {
    debounce?.cancel();
    if (activity != null || project != null) return;
    projects.clear();
    preview = null;
    loadPage();
  }

  void loadPage() {
    if (activity != null) return;
    load(
      tr('Searching $provider', '正在搜索 $provider'),
      () async {
        final text = query.text.trim();
        if (!widget.curseforge) {
          return searchPacks(
            query: text,
            offset: projects.length,
            preview: widget.preview,
          );
        }
        if (!await curseforgeConfigured()) {
          throw tr(
            'CurseForge search is unavailable. Import a local ZIP from the library.',
            '暂时无法在线浏览 CurseForge。可从资源库导入本地 ZIP 整合包。',
          );
        }
        return searchCurseforge(
          kind: 'modpack',
          query: text,
          offset: projects.length,
          preview: widget.preview,
        );
      },
      (page) {
        projects.addAll(page);
        preview ??= projects.firstOrNull;
        more = page.length == 30;
      },
    );
  }

  void versions(PackProject item) {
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
      (items) => releases = items,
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
      }
      activity = error = null;
    });
    if (index == 0) widget.onBack();
  }

  void review(PackRelease release) {
    if (activity != null) return;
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
    );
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
          : Column(
              spacing: 12,
              children: [
                if (item != null)
                  Align(
                    alignment: Alignment.centerLeft,
                    child: Text(
                      item.title,
                      style: AppTextStyle.headline.of(context),
                      maxLines: 2,
                      overflow: TextOverflow.ellipsis,
                    ),
                  ),
                if (error case final message?)
                  Row(
                    children: [
                      Expanded(
                        child: ConstrainedBox(
                          constraints: const BoxConstraints(maxHeight: 80),
                          child: SingleChildScrollView(
                            child: _problem(context, message),
                          ),
                        ),
                      ),
                      if (releases.isEmpty)
                        TextButton(
                          onPressed: item == null
                              ? loadPage
                              : () => versions(item),
                          child: Text(tr('Retry', '重试')),
                        ),
                    ],
                  ),
                Expanded(child: item == null ? results() : versionList()),
                CreationActions(
                  back: () => revisit(item == null ? 0 : 1),
                  search: item == null
                      ? SearchField(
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
                        )
                      : null,
                  next: item == null && preview != null
                      ? FilledButton(
                          key: ValueKey(activity == null),
                          onPressed: activity == null
                              ? () => versions(preview!)
                              : null,
                          child: Text(tr('Choose Version', '选择版本')),
                        )
                      : null,
                ),
              ],
            ),
    );
  }

  Widget status(String empty) {
    if (error != null || debounce?.isActive == true) {
      return const SizedBox.shrink();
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

  Widget projectIcon(PackProject item, double size) {
    final url = item.iconUrl;
    Widget fallback() => Image.asset(
      widget.curseforge
          ? 'assets/icons/curseforge.png'
          : 'assets/icons/book.png',
      width: size,
      height: size,
      fit: BoxFit.contain,
      color: widget.curseforge ? const Color(0xfff16436) : null,
    );
    return ClipRRect(
      borderRadius: BorderRadius.circular(size * .2),
      child: url == null
          ? fallback()
          : Image.network(
              url,
              width: size,
              height: size,
              cacheWidth: 192,
              fit: BoxFit.contain,
              excludeFromSemantics: true,
              errorBuilder: (_, _, _) => fallback(),
            ),
    );
  }

  Widget results() {
    final selected = preview;
    if (selected == null) return status(tr('No matching modpacks', '没有匹配的整合包'));
    final list = ListView.separated(
      key: PageStorageKey(query.text.trim()),
      padding: const EdgeInsets.symmetric(vertical: 4),
      separatorBuilder: (_, _) => const SizedBox(height: 8),
      itemCount: projects.length + (more && error == null ? 1 : 0),
      itemBuilder: (context, index) {
        if (index == projects.length) {
          return activity == null
              ? TextButton(
                  onPressed: loadPage,
                  child: Text(tr('Load more', '加载更多')),
                )
              : Center(
                  child: ActivityIndicator(size: 20, semanticLabel: activity),
                );
        }
        final item = projects[index];
        return ChoiceSurface(
          shape: AppShape.all(12),
          selected: selected == item,
          fill: context.colorScheme.choiceFill(selected == item),
          onPressed: () => setState(() => preview = item),
          child: ListRow(
            leading: projectIcon(item, 40),
            title: Text(
              item.title,
              maxLines: 2,
              overflow: TextOverflow.ellipsis,
            ),
            subtitle: Text(
              item.author,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
            ),
          ),
        );
      },
    );
    final detail = ListView(
      key: ValueKey(selected.id),
      padding: const EdgeInsets.symmetric(vertical: 4),
      children: [
        Row(
          spacing: 14,
          children: [
            projectIcon(selected, 64),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                spacing: 4,
                children: [
                  Text(
                    selected.title,
                    style: AppTextStyle.title2.of(context, emphasized: true),
                  ),
                  Text(selected.author, style: context.listSubtitleStyle),
                ],
              ),
            ),
          ],
        ),
        const SizedBox(height: 16),
        Text(selected.description),
        const SizedBox(height: 12),
        Text(
          tr('${selected.downloads} downloads', '下载 ${selected.downloads} 次'),
          style: context.listSubtitleStyle,
        ),
      ],
    );
    return LayoutBuilder(
      builder: (context, size) => size.maxWidth < 480
          ? Column(
              spacing: 12,
              children: [
                Expanded(child: list),
                Expanded(child: detail),
              ],
            )
          : Row(
              spacing: 20,
              children: [
                Expanded(flex: 4, child: list),
                Expanded(flex: 5, child: detail),
              ],
            ),
    );
  }

  Widget versionList() {
    if (releases.isEmpty || activity != null) {
      return status(tr('No versions available', '暂无可用版本'));
    }
    return ListView.separated(
      separatorBuilder: (_, _) => const SizedBox(height: 8),
      key: PageStorageKey(('versions', project!.id)),
      itemCount: releases.length,
      itemBuilder: (context, index) {
        final release = releases[index];
        final title = release.name.isEmpty
            ? release.number
            : release.name.endsWith(release.number)
            ? release.name
            : '${release.name} (${release.number})';
        return ListRow(
          title: Text(title),
          subtitle: Text(
            [
              if (release.games.isNotEmpty)
                'Minecraft ${release.games.join(', ')}',
              ...release.loaders,
            ].join(tr(', ', '、')),
          ),
          trailing: TextButton(
            onPressed: () => review(release),
            child: Text(tr('Review', '查看详情')),
          ),
        );
      },
    );
  }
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
