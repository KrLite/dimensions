import 'package:file_selector/file_selector.dart';
import 'package:flutter/services.dart' show PlatformException;
import 'package:flutter/widgets.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge.dart'
    show AnyhowException;
import 'package:prism_ui/prism_ui.dart';

import 'src/rust/api.dart';

Future<Instance?> importPack(BuildContext context, bool preview) async {
  final XFile? file;
  try {
    file = await openFile(
      acceptedTypeGroups: const [
        XTypeGroup(label: 'Modrinth modpack', extensions: ['mrpack']),
      ],
    );
  } on PlatformException {
    if (!context.mounted) return null;
    return showFloatingDialog<Instance>(
      context: context,
      child: const _ImportError('Could not open the file picker.'),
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
    title: 'Cannot Import Modpack',
    actions: [
      TextButton(
        onPressed: () => Navigator.pop(context),
        child: const Text('Close'),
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
    } on AnyhowException catch (e) {
      if (mounted) setState(() => error = e.message);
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
    } on AnyhowException catch (e) {
      if (!mounted) return;
      setState(() {
        installing = cancelling = false;
        error = e.message;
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
    } on AnyhowException catch (e) {
      if (!mounted || !cancelling) return;
      setState(() {
        cancelling = false;
        error = e.message;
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
                          child: const Text('Cancel'),
                        ),
                        TextButton(
                          key: ValueKey(name.text.trim().isEmpty),
                          onPressed: name.text.trim().isEmpty ? null : install,
                          child: const Text('Install'),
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
            ? 'Reading Modpack'
            : cancelling
            ? 'Cancelling…'
            : 'Installing Modpack',
        actions: [
          TextButton(
            key: ValueKey(cancelling),
            onPressed: cancelling
                ? null
                : installing
                ? cancel
                : () => Navigator.pop(context),
            child: const Text('Cancel'),
          ),
        ],
        child: Column(
          mainAxisSize: MainAxisSize.min,
          spacing: 12,
          children: [
            if (event != null && event.total > 0) ...[
              LinearProgressIndicator(value: event.done / event.total),
              Text('${event.done} of ${event.total}'),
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
            Text('Import Modpack', style: AppTextStyle.headline.of(context)),
            if (error != null) problem(),
            FilledInputTheme(
              child: Semantics(
                label: 'Instance name',
                child: TextField(
                  controller: name,
                  decoration: const InputDecoration(hintText: 'Instance name'),
                ),
              ),
            ),
            Text(
              'Minecraft ${pack.version} · ${pack.fabric ? 'Fabric' : 'Vanilla'}',
            ),
            const Text(
              'Modpacks can run code on your computer. Only install packs you trust.',
            ),
          ],
        ),
      ),
      ...files('Optional files', pack.optional, optional: true),
      ...files('Required files', pack.requiredFiles),
      ...files('Included files', pack.overrides),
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
