part of 'main.dart';

class _NewInstance extends StatefulWidget {
  const _NewInstance();
  @override
  State<_NewInstance> createState() => _NewInstanceState();
}

class _NewInstanceState extends State<_NewInstance> {
  final name = TextEditingController();
  String version = '26.4.1';
  bool fabric = false;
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
        fabric: fabric,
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
      title: 'New Instance',
      hasFields: true,
      actions: [
        TextButton(
          key: ValueKey(('cancel', busy)),
          onPressed: busy ? null : () => Navigator.pop(context),
          child: const Text('Cancel'),
        ),
        TextButton(
          key: ValueKey(('create', busy || name.text.trim().isEmpty)),
          onPressed: busy || name.text.trim().isEmpty ? null : save,
          child: busy
              ? const ActivityIndicator(size: 18, semanticLabel: 'Creating')
              : const Text('Create'),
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
              decoration: const InputDecoration(hintText: 'Instance name'),
              onSubmitted: (_) => save(),
            ),
            SegmentedControl<String>(
              segments: const [
                ('26.4.1', '26.4.1'),
                ('26.3', '26.3'),
                ('1.21.11', '1.21.11'),
              ],
              value: version,
              onChanged: (v) => setState(() => version = v),
            ),
            SegmentedControl<bool>(
              segments: const [(false, 'Vanilla'), (true, 'Fabric')],
              value: fabric,
              onChanged: (v) => setState(() => fabric = v),
            ),
            if (error != null) Text(error!),
          ],
        ),
      ),
    ),
  );
}
