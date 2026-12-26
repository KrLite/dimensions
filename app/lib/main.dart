import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge.dart'
    show AnyhowException;
import 'package:prism_ui/prism_ui.dart';

import 'src/rust/api.dart';
import 'src/rust/frb_generated.dart';
import 'strings.dart';

const _preview = kDebugMode && bool.fromEnvironment('DIMENSIONS_PREVIEW');

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  await RustLib.init();
  runApp(
    PrismApp(
      title: _preview ? 'Dimensions Preview' : 'Dimensions',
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
  List<Instance>? instances;
  String? error;
  String? active;
  String? failed;
  DemoProgress? progress;
  bool cancelling = false;

  @override
  void initState() {
    super.initState();
    load();
  }

  Future<void> load() async {
    setState(() => error = null);
    try {
      final rows = await listInstances(preview: _preview);
      if (mounted) setState(() => instances = rows);
    } catch (e) {
      if (mounted) setState(() => error = e.toString());
    }
  }

  Future<void> add() async {
    final created = await showFloatingDialog<Instance>(
      context: context,
      dismissible: false,
      child: const _NewInstance(),
    );
    if (mounted && created != null) {
      setState(() => instances!.insert(0, created));
    }
  }

  Future<void> play(Instance row) async {
    if (active != null) return;
    setState(() {
      active = row.id;
      failed = error = null;
    });
    try {
      await for (final event in playDemo(id: row.id, preview: _preview)) {
        if (!mounted) return;
        setState(() => progress = event);
      }
    } catch (e) {
      failed = row.id;
      error = e is AnyhowException ? e.message : e.toString();
    } finally {
      if (mounted) {
        setState(() {
          active = null;
          cancelling = false;
          progress = null;
        });
      }
    }
  }

  Future<void> cancel() async {
    setState(() => cancelling = true);
    if (!await cancelDemo() && mounted) setState(() => cancelling = false);
  }

  Widget card(Instance row) {
    final current = active == row.id;
    final event = current ? progress : null;
    final running = event?.stage == DemoStage.running;
    final starting = event?.stage == DemoStage.starting;
    final supported = row.version == '26.4.1' && !row.fabric;
    final problem = failed == row.id;
    final label = switch (event?.stage) {
      DemoStage.metadata => 'Checking game files',
      DemoStage.java => 'Preparing Java 25',
      DemoStage.libraries => 'Preparing game libraries',
      DemoStage.assets => 'Preparing assets',
      DemoStage.starting => 'Starting Minecraft',
      DemoStage.running => 'Demo running',
      null => '${row.version} · ${row.fabric ? 'Fabric' : 'Vanilla'}',
    };
    return Card(
      key: ValueKey(row.id),
      inert: true,
      isError: problem,
      padding: const EdgeInsets.symmetric(vertical: 8),
      child: Column(
        children: [
          ListRow(
            title: Text(row.name, maxLines: 1, overflow: TextOverflow.ellipsis),
            subtitle: Text(current && cancelling ? 'Cancelling…' : label),
            trailing: !supported
                ? const Text('Demo unavailable')
                : current
                ? running
                      ? null
                      : starting || event == null || cancelling
                      ? const ActivityIndicator(size: 20)
                      : TextButton(
                          onPressed: cancel,
                          child: const Text('Cancel'),
                        )
                : FilledButton(
                    onPressed: active == null ? () => play(row) : null,
                    child: Text(problem ? 'Retry' : 'Play Demo'),
                  ),
          ),
          if (event != null && !running && !starting)
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 6),
              child: LinearProgressIndicator(
                value: event.total > 0 ? event.verified / event.total : null,
              ),
            ),
          if (problem)
            Padding(padding: const EdgeInsets.all(16), child: Text(error!)),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) => Surface(
    color: context.colorScheme.surface,
    child: Center(
      child: SingleChildScrollView(
        padding: const EdgeInsets.all(24),
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 520),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            spacing: 12,
            children: [
              if (instances == null) ...[
                if (error != null) ...[
                  Text(error!),
                  FilledButton(onPressed: load, child: const Text('Retry')),
                ] else
                  const ActivityIndicator.page(
                    semanticLabel: 'Loading instances',
                  ),
              ] else ...[
                for (final row in instances!) card(row),
                if (instances!.isEmpty)
                  FilledButton(
                    onPressed: add,
                    child: const Text('New Instance'),
                  )
                else
                  TextButton(onPressed: add, child: const Text('New Instance')),
              ],
            ],
          ),
        ),
      ),
    ),
  );
}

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
          onPressed: busy ? null : () => Navigator.pop(context),
          child: const Text('Cancel'),
        ),
        TextButton(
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
