import 'package:flutter/widgets.dart';
import 'package:prism_ui/prism_ui.dart';

import 'src/rust/api.dart';
import 'src/rust/frb_generated.dart';
import 'strings.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  await RustLib.init();
  runApp(
    PrismApp(
      title: 'Dimensions',
      debugShowCheckedModeBanner: false,
      localizationsDelegates: const [PrismStrings()],
      builder: (context, child) => ViewScope(
        size: MediaQuery.sizeOf(context),
        isMobile: false,
        child: child!,
      ),
      home: const Library(),
    ),
  );
}

class Library extends StatefulWidget {
  const Library({super.key});
  @override
  State<Library> createState() => _LibraryState();
}

class _LibraryState extends State<Library> {
  final name = TextEditingController();
  List<Instance>? instances;
  String? error;
  String version = '26.4.1';
  bool fabric = false;
  bool editing = false;
  bool busy = false;

  @override
  void initState() {
    super.initState();
    load();
  }

  @override
  void dispose() {
    name.dispose();
    super.dispose();
  }

  Future<void> load() async {
    setState(() => error = null);
    try {
      final rows = await listInstances();
      if (mounted) setState(() => instances = rows);
    } catch (e) {
      if (mounted) setState(() => error = e.toString());
    }
  }

  void closeForm() {
    name.clear();
    setState(() {
      editing = false;
      error = null;
    });
  }

  Future<void> save() async {
    if (busy || name.text.trim().isEmpty) return;
    setState(() {
      busy = true;
      error = null;
    });
    try {
      final created = await createInstance(
        name: name.text,
        version: version,
        fabric: fabric,
      );
      if (!mounted) return;
      instances!.insert(0, created);
      closeForm();
    } catch (e) {
      if (mounted) setState(() => error = e.toString());
    } finally {
      if (mounted) setState(() => busy = false);
    }
  }

  @override
  Widget build(BuildContext context) => Surface(
    color: context.colorScheme.surface,
    child: Center(
      child: SingleChildScrollView(
        padding: const EdgeInsets.all(24),
        child: ConstrainedBox(
          constraints: BoxConstraints(maxWidth: editing ? 380 : 520),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            spacing: 16,
            children: [
              if (error != null) Text(error!, semanticsLabel: error),
              if (instances == null) ...[
                if (error != null)
                  FilledButton(onPressed: load, child: const Text('Retry'))
                else
                  const Text('Loading instances…'),
              ] else if (editing) ...[
                const Text(
                  'New Instance',
                  style: TextStyle(fontSize: 22, fontWeight: FontWeight.w600),
                ),
                IgnorePointer(
                  ignoring: busy,
                  child: Column(
                    spacing: 12,
                    children: [
                      TextField(
                        controller: name,
                        autofocus: true,
                        decoration: const InputDecoration(
                          hintText: 'Instance name',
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
                        onChanged: (v) => setState(() => version = v),
                      ),
                      SegmentedControl<bool>(
                        segments: const [(false, 'Vanilla'), (true, 'Fabric')],
                        value: fabric,
                        onChanged: (v) => setState(() => fabric = v),
                      ),
                    ],
                  ),
                ),
                Wrap(
                  spacing: 12,
                  children: [
                    TextButton(
                      onPressed: busy ? null : closeForm,
                      child: const Text('Cancel'),
                    ),
                    ListenableBuilder(
                      listenable: name,
                      builder: (_, _) => FilledButton(
                        onPressed: busy || name.text.trim().isEmpty
                            ? null
                            : save,
                        child: Text(busy ? 'Creating…' : 'Create'),
                      ),
                    ),
                  ],
                ),
              ] else ...[
                for (final row in instances!)
                  ListRow(
                    key: ValueKey(row.id),
                    title: Text(
                      row.name,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                    ),
                    trailing: Text(
                      '${row.version} · ${row.fabric ? 'Fabric' : 'Vanilla'}',
                    ),
                  ),
                FilledButton(
                  onPressed: () => setState(() => editing = true),
                  child: const Text('New Instance'),
                ),
              ],
            ],
          ),
        ),
      ),
    ),
  );
}
