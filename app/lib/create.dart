part of 'main.dart';

class _NewInstance extends StatefulWidget {
  const _NewInstance();
  @override
  State<_NewInstance> createState() => _NewInstanceState();
}

class _NewInstanceState extends State<_NewInstance> {
  final name = TextEditingController();
  String version = '26.4.1';
  String loader = 'Vanilla';
  bool busy = false;
  String? error;

  @override
  void dispose() {
    name.dispose();
    super.dispose();
  }

  Future<void> save() async {
    if (busy || name.text.trim().isEmpty) return;
    setState(() {
      busy = true;
      error = null;
    });
    try {
      final row = await createInstance(
        name: name.text,
        version: version,
        loader: loader,
        preview: _preview,
      );
      if (mounted) Navigator.pop(context, row);
    } catch (e) {
      if (mounted) {
        setState(() {
          busy = false;
          error = e.toString();
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: name,
    builder: (context, _) => AlertDialog(
      title: tr('New Instance', '新建实例'),
      hasFields: true,
      actions: [
        TextButton(
          key: ValueKey(('cancel', busy)),
          onPressed: busy ? null : () => Navigator.pop(context),
          child: Text(tr('Cancel', '取消')),
        ),
        TextButton(
          key: ValueKey(('create', busy || name.text.trim().isEmpty)),
          onPressed: busy || name.text.trim().isEmpty ? null : save,
          child: busy
              ? ActivityIndicator(
                  size: 18,
                  semanticLabel: tr('Creating', '正在创建'),
                )
              : Text(tr('Create', '创建')),
        ),
      ],
      child: IgnorePointer(
        ignoring: busy,
        child: Column(
          spacing: 12,
          mainAxisSize: MainAxisSize.min,
          children: [
            TextField(
              controller: name,
              autofocus: true,
              decoration: InputDecoration(
                hintText: tr('Instance name', '实例名称'),
              ),
              onSubmitted: (_) => save(),
            ),
            SegmentedControl<String>(
              segments: const [
                ('26.4.1', '26.4.1'),
                ('26.3', '26.3'),
                ('1.21.11', '1.21.11'),
              ],
              value: version,
              onChanged: (v) => setState(() {
                version = v;
                if (v != '26.3' &&
                    (loader == 'NeoForge' || loader == 'Quilt')) {
                  loader = 'Vanilla';
                }
              }),
            ),
            SegmentedControl<String>(
              segments: [
                ('Vanilla', tr('Vanilla', '原版')),
                ('Fabric', 'Fabric'),
                if (version == '26.3') ('NeoForge', 'NeoForge'),
                if (version == '26.3') ('Quilt', 'Quilt'),
              ],
              value: loader,
              onChanged: (v) => setState(() => loader = v),
            ),
            if (error != null) Text(error!),
          ],
        ),
      ),
    ),
  );
}
