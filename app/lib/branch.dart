part of 'main.dart';

extension _BranchActions on _LibraryState {
  List<PopupMenuItem> branchItems(Instance row) {
    final parent = row.sourceId == null
        ? null
        : widget.rows
              .where((r) => r.id == row.sourceId && !r.archived)
              .firstOrNull;
    return [
      PopupMenuItem(
        section: const PopupMenuSection(),
        glyph: const Glyph([
          GlyphPath(
            'M6 21 V3 M6 14 C6 10 18 13 18 6 M14 6 L18 2 L22 6',
            role: GlyphRole.line,
          ),
        ]),
        label: t.branches.create,
        onPressed: () => branchFrom(row),
      ),
      if (row.sourceId != null || widget.rows.any((r) => r.sourceId == row.id))
        PopupMenuItem(
          glyph: Glyphs.sort,
          label: t.branches.family,
          onPressed: () => inspectBranches(row),
        ),
      if (row.sourceId != null)
        PopupMenuItem(
          glyph: Glyphs.arrowBack,
          label: parent == null ? t.branches.unavailable : t.branches.goBack,
          subtitle: parent?.name ?? row.sourceName,
          onPressed: parent == null ? null : () => returnToSource(row),
        ),
    ];
  }

  void inspectBranches(Instance row) => run(() async {
    final family = await branchFamily(preview: _preview, id: row.id);
    if (!mounted || !widget.visible || widget.current?.id != row.id) return;
    final target = await showFloatingDialog<String>(
      context: context,
      child: _BranchFamilyDialog(row: row, family: family),
    );
    if (target == null ||
        !mounted ||
        !widget.visible ||
        widget.current?.id != row.id) {
      return;
    }
    if (target == row.sourceId) {
      await _selectSource(row);
      return;
    }
    final current = await branchFamily(preview: _preview, id: row.id);
    if (!mounted || !widget.visible || widget.current?.id != row.id) return;
    if (!current.children
        .followedBy(current.siblings)
        .any((item) => item.id == target && !item.archived)) {
      await widget.onChange();
      throw t.resources.unavailable;
    }
    showDetail();
    await widget.onChange(target);
  });
  void branchFrom(Instance row) => run(() async {
    final child = await showFloatingDialog<Instance>(
      context: context,
      child: _BranchDialog(source: row),
    );
    if (!mounted || child == null) return;
    if (!widget.visible || widget.current?.id != row.id) {
      await widget.onChange();
      return;
    }
    await selectCreated(child);
  });

  void returnToSource(Instance row) => run(() => _selectSource(row));

  Future<void> _selectSource(Instance row) async {
    final parent = await branchSource(preview: _preview, id: row.id);
    if (!mounted || !widget.visible || widget.current?.id != row.id) return;
    if (parent == null || parent.id != row.sourceId) {
      await widget.onChange();
      throw t.branches.unavailable;
    }
    showDetail();
    widget.onSelect(parent);
  }
}

class _BranchFamilyDialog extends StatefulWidget {
  const _BranchFamilyDialog({required this.row, required this.family});
  final Instance row;
  final BranchFamily family;
  @override
  State<_BranchFamilyDialog> createState() => _BranchFamilyDialogState();
}

class _BranchFamilyDialogState extends State<_BranchFamilyDialog> {
  Future<BranchComparison?>? comparison;

  Future<BranchComparison?> load() async {
    try {
      return await branchComparison(preview: _preview, id: widget.row.id);
    } on Object catch (error) {
      if (!_isBridgeError(error)) rethrow;
      return null;
    }
  }

  void compare() {
    final request = load();
    setState(() {
      comparison = request;
    });
  }

  Widget relative(
    String id,
    String name, {
    required bool archived,
    bool missing = false,
    bool disambiguate = false,
  }) {
    final active = !archived && !missing;
    return PressRegion(
      key: ValueKey(id),
      shape: AppShape.all(AppCorner.sm),
      onTap: active ? () => Navigator.pop(context, id) : null,
      child: ListRow(
        title: Text(name),
        subtitle: active && !disambiguate
            ? null
            : Text(
                [
                  if (disambiguate) id,
                  if (!active)
                    missing ? t.branches.unavailable : t.library.archived,
                ].join('\n'),
              ),
        trailing: active
            ? const GlyphIcon(Glyphs.chevronForward, size: 16)
            : null,
      ),
    );
  }

  Iterable<Widget> members(List<BranchMember> items) sync* {
    final counts = <String, int>{};
    for (final item in items) {
      counts.update(item.name, (n) => n + 1, ifAbsent: () => 1);
    }
    for (final item in items) {
      yield relative(
        item.id,
        item.name,
        archived: item.archived,
        disambiguate: counts[item.name]! > 1,
      );
    }
  }

  Widget relatives() {
    final family = widget.family;
    final origin = family.origin;
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (origin != null) ...[
          Text(t.branches.source),
          relative(
            origin.id,
            origin.currentName ?? origin.createdName,
            archived: origin.archived,
            missing: origin.currentName == null,
          ),
        ] else if (widget.row.sourceId != null)
          Text(t.branches.unavailable),
        for (final (label, items) in [
          (t.branches.siblings, family.siblings),
          (t.branches.children, family.children),
        ])
          if (items.isNotEmpty) ...[Text(label), ...members(items)],
      ],
    );
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: comparison == null ? widget.row.name : t.branches.compare,
    actions: [
      TextButton(
        onPressed: () => Navigator.pop(context),
        child: Text(t.common.close),
      ),
      if (comparison != null)
        TextButton(
          onPressed: () => setState(() => comparison = null),
          child: Text(t.common.back),
        )
      else if (widget.family.origin != null)
        TextButton(onPressed: compare, child: Text(t.branches.compare)),
    ],
    child: SizedBox(
      width: 480,
      child: comparison == null
          ? relatives()
          : FutureBuilder<BranchComparison?>(
              future: comparison,
              builder: (context, snapshot) {
                if (snapshot.connectionState != ConnectionState.done) {
                  return Center(
                    child: ActivityIndicator(
                      size: 22,
                      semanticLabel: t.branches.comparing,
                    ),
                  );
                }
                if (snapshot.hasError) {
                  Error.throwWithStackTrace(
                    snapshot.error!,
                    snapshot.stackTrace!,
                  );
                }
                final result = snapshot.data;
                if (result == null) {
                  return Column(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      Text(t.branches.unverified),
                      TextButton(
                        onPressed: compare,
                        child: Text(t.common.retry),
                      ),
                    ],
                  );
                }
                return _BranchChanges(value: result);
              },
            ),
    ),
  );
}

class _BranchChanges extends StatelessWidget {
  const _BranchChanges({required this.value});
  final BranchComparison value;

  String describe(BranchChange item) {
    final state = item.afterEnabled == true
        ? t.branches.enabled
        : t.branches.disabled;
    return [
      switch (item.kind) {
        BranchChangeKind.added => t.branches.added,
        BranchChangeKind.removed => t.branches.removed,
        BranchChangeKind.changed => t.branches.changed,
        BranchChangeKind.enabled => t.branches.enabled,
        BranchChangeKind.disabled => t.branches.disabled,
      },
      if (item.kind == BranchChangeKind.changed &&
              item.afterEnabled != item.beforeEnabled ||
          item.kind == BranchChangeKind.added && item.afterEnabled == false)
        state,
    ].join(t.common.listSeparator);
  }

  @override
  Widget build(BuildContext context) {
    final version = value.versionBefore != value.versionNow;
    final loader = value.loaderBefore != value.loaderNow;
    final count = value.mods.length + value.configs.length;
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: 8,
      children: [
        if (value.pending) Text(t.branches.pending),
        if (version)
          Text('Minecraft ${value.versionBefore} → ${value.versionNow}'),
        if (loader) Text('${value.loaderBefore} → ${value.loaderNow}'),
        if (!version && !loader && count == 0) Text(t.branches.unchanged),
        if (count > 0)
          ConstrainedBox(
            constraints: BoxConstraints(
              maxHeight: MediaQuery.sizeOf(context).height * .43,
            ),
            child: ListView.builder(
              shrinkWrap: true,
              itemCount: count,
              itemBuilder: (context, index) {
                final mod = index < value.mods.length;
                final offset = mod ? index : index - value.mods.length;
                final item = mod ? value.mods[offset] : value.configs[offset];
                final row = ListRow(
                  title: Text(item.path),
                  subtitle: Text(describe(item)),
                );
                if (offset != 0) return row;
                return Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(mod ? t.library.mods : t.branches.configs),
                    row,
                  ],
                );
              },
            ),
          ),
      ],
    );
  }
}

class _BranchDialog extends StatefulWidget {
  const _BranchDialog({required this.source});
  final Instance source;
  @override
  State<_BranchDialog> createState() => _BranchDialogState();
}

class _BranchDialogState extends State<_BranchDialog> {
  late final name = TextEditingController(
    text: t.branches.name(source: widget.source.name),
  );
  final selected = <String>{};
  BranchReview? review;
  String? error, cancelId;
  bool writing = false, cancelling = false, sent = false;

  @override
  void initState() {
    super.initState();
    load();
  }

  Future<void> load() async {
    try {
      final value = await branchReview(
        preview: _preview,
        sourceId: widget.source.id,
      );
      if (!mounted) return;
      setState(() {
        review = value;
        selected.clear();
        error = null;
      });
    } on Object catch (failure) {
      if (!_isBridgeError(failure)) rethrow;
      if (mounted) setState(() => error = _message(failure));
    }
  }

  @override
  void dispose() {
    name.dispose();
    super.dispose();
  }

  void cancel() {
    if (!writing) {
      Navigator.pop(context);
      return;
    }
    if (!cancelling) setState(() => cancelling = true);
    if (cancelId != null && !sent) {
      sent = true;
      unawaited(
        cancelOperation(
          preview: _preview,
          operationId: cancelId!,
        ).onError((_, _) => false),
      );
    }
  }

  Future<void> create() async {
    final input = review;
    if (writing || input == null) return;
    setState(() {
      writing = true;
      error = null;
      cancelId = null;
      sent = cancelling = false;
    });
    Instance? child;
    OperationFailure? failure;
    try {
      await pendingWrites.run(() async {
        await for (final event in createBranch(
          preview: _preview,
          sourceId: widget.source.id,
          operationId: input.operationId,
          confirmation: input.confirmation,
          name: name.text.trim(),
          worldIds: selected.toList(growable: false),
        )) {
          child ??= event.instance;
          failure ??= event.failure;
          cancelId ??= event.cancelId;
          if (cancelling && child == null && failure == null) cancel();
        }
      });
    } on Object catch (e) {
      if (!_isBridgeError(e)) rethrow;
      error = _message(e);
    }
    if (!mounted) return;
    if (child != null || failure?.category == 'cancelled') {
      Navigator.pop(context, child);
      return;
    }
    setState(() {
      writing = false;
      cancelling = false;
      error ??= failure?.message ?? t.branches.missing;
    });
  }

  @override
  Widget build(BuildContext context) {
    final input = review;
    final valid =
        name.text.trim().isNotEmpty && name.text.trim().runes.length <= 80;
    final locked = writing || error != null;
    final bytes = input?.worlds
        .where((item) => selected.contains(item.id))
        .fold(input.bytes, (n, item) => n + item.bytes);
    return PopScope<Instance>(
      canPop: !writing,
      onPopInvokedWithResult: (popped, _) {
        if (!popped && writing) cancel();
      },
      child: AlertDialog(
        title: t.branches.title,
        hasFields: true,
        actions: [
          TextButton(
            key: ValueKey(cancelling),
            onPressed: cancelling ? null : cancel,
            child: Text(cancelling ? t.common.cancelling : t.common.cancel),
          ),
          if (error != null)
            TextButton(
              onPressed: input == null
                  ? () {
                      setState(() => error = null);
                      load();
                    }
                  : create,
              child: Text(t.common.retry),
            )
          else if (input != null)
            TextButton(
              key: ValueKey((writing, valid)),
              onPressed: writing || !valid ? null : create,
              child: Text(writing ? t.creation.creating : t.creation.create),
            ),
        ],
        child: SizedBox(
          width: 410,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: 10,
            children: [
              if (input == null && error == null)
                Center(
                  child: ActivityIndicator(
                    size: 22,
                    semanticLabel: t.branches.loading,
                  ),
                ),
              if (input != null) ...[
                Text(
                  '${input.sourceName} (${input.version}, ${input.loader})',
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                ),
                TextField(
                  controller: name,
                  autofocus: true,
                  readOnly: locked,
                  decoration: InputDecoration(hintText: t.common.instanceName),
                  onChanged: (_) => setState(() {}),
                ),
                if (input.worlds.isNotEmpty) ...[
                  Text(t.branches.copy),
                  ConstrainedBox(
                    constraints: BoxConstraints(
                      maxHeight: math.min(
                        210,
                        MediaQuery.sizeOf(context).height * .25,
                      ),
                    ),
                    child: ListView.builder(
                      shrinkWrap: true,
                      itemCount: input.worlds.length,
                      itemBuilder: (context, index) {
                        final item = input.worlds[index];
                        void toggle() {
                          if (locked) return;
                          setState(() {
                            if (!selected.add(item.id)) {
                              selected.remove(item.id);
                            }
                          });
                        }

                        return MergeSemantics(
                          child: PressRegion(
                            onTap: locked ? null : toggle,
                            shape: AppShape.all(AppCorner.sm),
                            child: ListRow(
                              title: Text(
                                item.name,
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                              ),
                              subtitle: Text(
                                [
                                  if (item.trial) t.branches.trial,
                                  if (item.folder != item.name) item.folder,
                                  transferSize(item.bytes.toInt()),
                                ].join(t.common.listSeparator),
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                              ),
                              leading: ExcludeFocus(
                                child: Checkbox(
                                  value: selected.contains(item.id),
                                  onChanged: locked ? null : (_) => toggle(),
                                ),
                              ),
                            ),
                          ),
                        );
                      },
                    ),
                  ),
                ],
                Text(t.branches.size(size: transferSize(bytes!.toInt()))),
              ],
              if (error case final reason?)
                Text(
                  reason,
                  style: TextStyle(color: context.colorScheme.error),
                  maxLines: 4,
                  overflow: TextOverflow.ellipsis,
                ),
            ],
          ),
        ),
      ),
    );
  }
}
