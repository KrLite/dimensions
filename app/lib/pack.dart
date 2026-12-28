import 'package:file_selector/file_selector.dart';
import 'package:flutter/services.dart' show PlatformException;
import 'package:flutter/widgets.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge.dart'
    show AnyhowException;
import 'package:prism_ui/prism_ui.dart';

import 'src/rust/api.dart';
import 'strings.dart';

Future<Instance?> importPack(BuildContext context, bool preview) async {
  final XFile? file;
  try {
    file = await openFile(
      acceptedTypeGroups: [
        XTypeGroup(
          label: tr('Modrinth modpack', 'Modrinth 整合包'),
          extensions: const ['mrpack'],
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
  const _PackDialog({required this.path, required this.preview});
  final String path;
  final bool preview;

  @override
  State<_PackDialog> createState() => _PackDialogState();
}

class _PackDialogState extends State<_PackDialog> {
  final name = TextEditingController();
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
    name.dispose();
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
    try {
      final events = installPack(
        preview: widget.preview,
        path: widget.path,
        digest: review!.digest,
        name: instanceName,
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
    final pack = review;
    if (pack == null && error != null) return _ImportError(error!);
    if (pack == null || installing) return progressDialog();

    return Center(
      child: Padding(
        padding: const EdgeInsets.all(24),
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 480, maxHeight: 560),
          child: Surface(
            color: context.surfaceLevel.colorOf(context.colorScheme),
            shape: AppShape.all(AppCorner.alert),
            child: Padding(
              padding: const EdgeInsets.all(20),
              child: Column(
                mainAxisSize: MainAxisSize.min,
                spacing: 16,
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Flexible(child: contents(pack)),
                  ListenableBuilder(
                    listenable: name,
                    builder: (context, _) => AlertActions(
                      actions: [
                        TextButton(
                          onPressed: () => Navigator.pop(context),
                          child: Text(tr('Cancel', '取消')),
                        ),
                        TextButton(
                          key: ValueKey(name.text.trim().isEmpty),
                          onPressed: name.text.trim().isEmpty ? null : install,
                          child: Text(tr('Install', '安装')),
                        ),
                      ],
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget progressDialog() {
    final event = progress;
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
            if (error != null) problem(),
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
            Text(
              tr('Import Modpack', '导入整合包'),
              style: AppTextStyle.headline.of(context),
            ),
            if (error != null) problem(),
            FilledInputTheme(
              child: Semantics(
                label: tr('Instance name', '实例名称'),
                child: TextField(
                  controller: name,
                  decoration: InputDecoration(
                    hintText: tr('Instance name', '实例名称'),
                  ),
                ),
              ),
            ),
            Text(
              'Minecraft ${pack.version} · ${pack.fabric ? 'Fabric' : tr('Vanilla', '原版')}',
            ),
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

  Widget problem() => Semantics(
    liveRegion: true,
    child: Text(error!, style: TextStyle(color: context.colorScheme.error)),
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
