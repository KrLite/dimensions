part of 'main.dart';

String _description(Instance row) =>
    '${row.version} · ${row.fabric ? 'Fabric 0.20.1' : 'Vanilla'}';

typedef _Guard = Future<void> Function(Future<void> Function());

class _Library extends StatefulWidget {
  const _Library({
    required this.rows,
    required this.current,
    required this.locked,
    required this.onSelect,
    required this.onHome,
    required this.onChange,
    required this.onPlay,
    required this.onAdd,
    required this.guard,
  });
  final List<Instance> rows;
  final Instance? current;
  final bool locked;
  final ValueChanged<Instance> onSelect, onHome;
  final Future<void> Function([String?]) onChange;
  final void Function(Instance, {bool verify}) onPlay;
  final void Function({bool pack}) onAdd;
  final _Guard guard;
  @override
  State<_Library> createState() => _LibraryState();
}

enum _Tab { settings, mods, logs }

class _LibraryState extends State<_Library> {
  String query = '';
  bool archived = false;
  _Tab tab = _Tab.settings;
  bool compactDetail = false;
  @override
  void didUpdateWidget(_Library oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.current?.id != widget.current?.id) {
      tab = _Tab.settings;
      archived = false;
    }
  }

  void update(
    Instance row, {
    String? name,
    int? memory,
    bool? pin,
    bool? archive,
  }) => widget.guard(() async {
    await updateInstance(
      id: row.id,
      name: name ?? row.name,
      memoryMb: memory ?? row.memoryMb,
      archived: archive ?? row.archived,
      pinned: archive == true ? false : pin ?? row.pinned,
      preview: _preview,
    );
    await widget.onChange(row.id);
    if (mounted && archive != null) {
      setState(() {
        archived = false;
        compactDetail = false;
      });
    }
  });
  Widget sidebar(bool compact) {
    final visible = widget.rows
        .where(
          (r) =>
              r.archived == archived &&
              '${r.name} ${_description(r)}'.toLowerCase().contains(
                query.toLowerCase(),
              ),
        )
        .toList();
    return Column(
      spacing: 10,
      children: [
        SearchField(
          hintText: 'Search instances',
          onChanged: (value) => setState(() => query = value),
        ),
        SegmentedControl<bool>(
          value: archived,
          segments: const [(false, 'Instances'), (true, 'Archived')],
          onChanged: (v) => setState(() => archived = v),
        ),
        Expanded(
          child: visible.isEmpty
              ? Center(
                  child: Text(
                    query.isNotEmpty
                        ? 'No matches'
                        : archived
                        ? 'No archived instances'
                        : 'No instances',
                  ),
                )
              : ListView.builder(
                  itemCount: visible.length,
                  itemBuilder: (context, i) {
                    final row = visible[i];
                    return Padding(
                      padding: const EdgeInsets.only(bottom: 6),
                      child: Card(
                        isSelected: !archived && widget.current?.id == row.id,
                        inert: archived,
                        fill: !archived && widget.current?.id == row.id
                            ? context.colorScheme.primary.withValues(alpha: .16)
                            : null,
                        onPressed: archived
                            ? null
                            : () {
                                widget.onSelect(row);
                                setState(() => compactDetail = true);
                              },
                        child: ListRow(
                          title: Text(
                            row.name,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                          ),
                          subtitle: Text(_description(row)),
                          trailing: archived
                              ? TextButton(
                                  onPressed: widget.locked
                                      ? null
                                      : () => update(row, archive: false),
                                  child: const Text('Restore'),
                                )
                              : row.pinned
                              ? const Text('Pinned')
                              : null,
                        ),
                      ),
                    );
                  },
                ),
        ),
        Wrap(
          children: [
            TextButton(
              onPressed: () => widget.onAdd(),
              child: const Text('New Instance'),
            ),
            TextButton(
              onPressed: () => widget.onAdd(pack: true),
              child: const Text('Import…'),
            ),
          ],
        ),
      ],
    );
  }

  Widget detail(Instance row, bool compact) => Column(
    spacing: 12,
    children: [
      Row(
        spacing: 8,
        children: [
          if (compact)
            TextButton(
              onPressed: () => setState(() => compactDetail = false),
              child: const Text('Back'),
            ),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  row.name,
                  style: const TextStyle(
                    fontWeight: FontWeight.bold,
                    fontSize: 20,
                  ),
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                ),
                Text(_description(row)),
              ],
            ),
          ),
          TextButton(
            onPressed: () => widget.onHome(row),
            child: const Text('Show on Home'),
          ),
          FilledButton(
            key: ValueKey(widget.locked),
            onPressed: widget.locked ? null : () => widget.onPlay(row),
            child: const Text('Play'),
          ),
        ],
      ),
      SegmentedControl<_Tab>(
        segments: [
          (_Tab.settings, 'Settings'),
          if (row.fabric) (_Tab.mods, 'Mods'),
          (_Tab.logs, 'Logs'),
        ],
        value: tab,
        onChanged: (t) => setState(() => tab = t),
      ),
      Expanded(
        child: IndexedStack(
          index: tab.index,
          children: [
            _Editor(
              key: ValueKey(('editor', row.id)),
              row: row,
              locked: widget.locked,
              guard: widget.guard,
              onSave: (name, memory) => update(row, name: name, memory: memory),
              onPin: () => update(row, pin: !row.pinned),
              onArchive: () => update(row, archive: true),
              verify: () => widget.onPlay(row, verify: true),
              refresh: widget.onChange,
            ),
            if (row.fabric)
              ModsPanel(
                key: ValueKey(('mods', row.id)),
                instance: row,
                preview: _preview,
                locked: widget.locked,
              )
            else
              const SizedBox.shrink(),
            if (tab == _Tab.logs)
              _Logs(key: ValueKey(row.id), id: row.id)
            else
              const SizedBox.shrink(),
          ],
        ),
      ),
    ],
  );

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(20, 8, 20, 16),
    child: LayoutBuilder(
      builder: (context, size) {
        final compact = size.maxWidth < 720;
        final row = widget.current;
        if (compact) {
          return compactDetail && row != null
              ? detail(row, true)
              : sidebar(true);
        }
        return Row(
          spacing: 20,
          children: [
            SizedBox(width: 250, child: sidebar(false)),
            Expanded(
              child: row == null || archived
                  ? const SizedBox.shrink()
                  : detail(row, false),
            ),
          ],
        );
      },
    ),
  );
}

class _Editor extends StatefulWidget {
  const _Editor({
    super.key,
    required this.row,
    required this.locked,
    required this.onSave,
    required this.onPin,
    required this.onArchive,
    required this.verify,
    required this.refresh,
    required this.guard,
  });
  final Instance row;
  final bool locked;
  final void Function(String, int) onSave;
  final VoidCallback onPin, onArchive, verify;
  final Future<void> Function([String?]) refresh;
  final _Guard guard;
  @override
  State<_Editor> createState() => _EditorState();
}

class _EditorState extends State<_Editor> {
  late final name = TextEditingController(text: widget.row.name);
  late double memory = widget.row.memoryMb.toDouble();
  @override
  void dispose() {
    name.dispose();
    super.dispose();
  }

  void duplicate() => widget.guard(() async {
    final row = await duplicateInstance(
      id: widget.row.id,
      name: '${widget.row.name} Copy',
      preview: _preview,
    );
    await widget.refresh(row.id);
  });
  void cover(bool clear) => widget.guard(() async {
    final row = widget.row;
    final file = clear
        ? null
        : await openFile(
            acceptedTypeGroups: const [
              XTypeGroup(
                label: 'Cover image',
                extensions: ['jpg', 'jpeg', 'png', 'webp'],
              ),
            ],
          );
    if (!clear && file == null) return;
    await setCover(preview: _preview, id: row.id, path: file?.path);
    if (row.coverPath != null) await FileImage(File(row.coverPath!)).evict();
    await widget.refresh();
  });
  @override
  Widget build(BuildContext context) {
    final row = widget.row;
    final locked = widget.locked;
    return ListView(
      children: [
        TextField(
          controller: name,
          decoration: const InputDecoration(hintText: 'Instance name'),
          onChanged: (_) => setState(() {}),
        ),
        const SizedBox(height: 10),
        Row(
          children: [
            Text('Memory · ${memory.round()} MB'),
            Expanded(
              child: Slider(
                value: memory,
                min: 1024,
                max: 32768,
                divisions: 62,
                onChanged: (value) => setState(() => memory = value),
              ),
            ),
            FilledButton(
              key: ValueKey(
                locked ||
                    name.text.trim().isEmpty ||
                    (name.text == row.name && memory == row.memoryMb),
              ),
              onPressed:
                  locked ||
                      name.text.trim().isEmpty ||
                      (name.text == row.name && memory == row.memoryMb)
                  ? null
                  : () => widget.onSave(name.text, memory.round()),
              child: const Text('Save'),
            ),
          ],
        ),
        const SizedBox(height: 10),
        ListRow(
          title: const Text('Pin to Home'),
          trailing: Switch(
            value: row.pinned,
            onChanged: locked ? null : (_) => widget.onPin(),
          ),
        ),
        ListRow(
          title: const Text('Cover'),
          trailing: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              if (row.coverPath != null)
                TextButton(
                  onPressed: () => cover(true),
                  child: const Text('Reset'),
                ),
              TextButton(
                onPressed: () => cover(false),
                child: const Text('Choose Image…'),
              ),
            ],
          ),
        ),
        ListRow(
          title: Text(row.version == '1.21.11' ? 'Java 21' : 'Java 25'),
          trailing: TextButton(
            key: ValueKey(locked),
            onPressed: locked ? null : widget.verify,
            child: const Text('Install or Repair'),
          ),
        ),
        Wrap(
          spacing: 4,
          children: [
            for (final screenshots in [false, true])
              TextButton(
                onPressed: () => widget.guard(
                  () => openFolder(
                    preview: _preview,
                    id: row.id,
                    screenshots: screenshots,
                  ),
                ),
                child: Text(screenshots ? 'Screenshots' : 'Open Folder'),
              ),
            TextButton(
              key: ValueKey(('copy', locked)),
              onPressed: locked ? null : duplicate,
              child: const Text('Copy Settings'),
            ),
            TextButton(
              key: ValueKey(('archive', locked)),
              onPressed: locked ? null : widget.onArchive,
              child: const Text('Archive'),
            ),
          ],
        ),
      ],
    );
  }
}

class _Logs extends StatefulWidget {
  const _Logs({super.key, required this.id});
  final String id;
  @override
  State<_Logs> createState() => _LogsState();
}

class _LogsState extends State<_Logs> {
  late Future<String> log = sessionLog(preview: _preview, id: widget.id);
  @override
  Widget build(BuildContext context) => Column(
    children: [
      Align(
        alignment: Alignment.centerRight,
        child: TextButton(
          onPressed: () => setState(
            () => log = sessionLog(preview: _preview, id: widget.id),
          ),
          child: const Text('Refresh'),
        ),
      ),
      Expanded(
        child: FutureBuilder<String>(
          future: log,
          builder: (context, snapshot) {
            if (snapshot.hasError) return Text(_message(snapshot.error!));
            if (!snapshot.hasData) {
              return const Center(child: ActivityIndicator(size: 22));
            }
            if (snapshot.data!.isEmpty) {
              return const Center(child: Text('No session log yet'));
            }
            return SingleChildScrollView(
              reverse: true,
              child: Text(
                snapshot.data!,
                style: const TextStyle(fontFamily: 'monospace', fontSize: 12),
              ),
            );
          },
        ),
      ),
    ],
  );
}
