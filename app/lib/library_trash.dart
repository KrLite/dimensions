part of 'main.dart';

ButtonStyle _destructiveStyle(BuildContext context) => ButtonStyle.from(
  backgroundColor: context.colorScheme.errorContainer,
  foregroundColor: context.colorScheme.onErrorContainer,
);

extension _InstanceTrash on _LibraryState {
  Future<T?> _readTrash<T>(Future<T> Function() read) async {
    T? value;
    await run(() async {
      value = await read();
    });
    return value;
  }

  Future<void> trashInstance(Instance row) async {
    final initial = await _readTrash(
      () => previewInstanceRemoval(preview: _preview, id: row.id),
    );
    if (!mounted || !widget.visible || !archived || initial == null) return;
    var review = initial;
    String? destination;
    if (review.worlds.any((world) => world.independent)) {
      final choices = {
        for (final other in widget.rows)
          if (!other.archived) other.id: other.name,
      };
      if (choices.isEmpty) {
        widget.notify(t.library.needDestination);
        return;
      }
      final target = await chooseDestination(
        choices,
        t.library.copyIndependent,
        action: t.library.reviewRecovery,
      );
      if (target == null || !mounted) return;
      destination = choices[target];
      // The fingerprint includes the selected destination and the world inventory.
      final next = await _readTrash(
        () => previewInstanceRemoval(
          preview: _preview,
          id: row.id,
          target: target,
        ),
      );
      if (!mounted || !widget.visible || !archived || next == null) return;
      review = next;
    }
    final confirmed = await showAppDialog<List<String>>(
      context: context,
      child: _RemovalReview(review: review, destination: destination),
    );
    if (confirmed == null ||
        !mounted ||
        widget.locked ||
        !widget.rows.contains(row)) {
      return;
    }
    await run(() async {
      await pendingWrites.run(
        () => confirmInstanceRemoval(
          preview: _preview,
          id: row.id,
          target: review.target,
          fingerprint: review.fingerprint,
          confirmedPrivate: confirmed,
        ),
      );
      if (mounted) await widget.onChange();
    });
  }

  Future<void> showTrash() async {
    final entries = await _readTrash(() => removedInstances(preview: _preview));
    if (!mounted || !widget.visible || !archived || entries == null) return;
    final entry = await showAppDialog<RemovalReceipt>(
      context: context,
      child: AlertDialog(
        title: t.library.trash,
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context),
            child: Text(t.common.close),
          ),
        ],
        child: entries.isEmpty
            ? Text(t.library.emptyTrash)
            : SizedBox(
                width: 440,
                child: ListView.builder(
                  shrinkWrap: true,
                  itemCount: entries.length,
                  itemBuilder: (_, i) {
                    final item = entries[i];
                    return ListRow(
                      leading: const GlyphIcon(Tabler.box, size: 20),
                      title: TooltipLabel(item.preview.name, maxLines: 1),
                      subtitle: item.preview.worlds.isEmpty
                          ? null
                          : TooltipLabel(
                              item.preview.worlds
                                  .map((w) => w.name)
                                  .join(t.common.listSeparator),
                              maxLines: 2,
                            ),
                      trailing: TextButton(
                        onPressed: () => Navigator.pop(context, item),
                        child: Text(t.library.restoreArchive),
                      ),
                    );
                  },
                ),
              ),
      ),
    );
    if (entry == null || !mounted || widget.locked) return;
    await run(() async {
      await pendingWrites.run(
        () => restoreRemovedInstance(
          preview: _preview,
          removalId: entry.removalId,
        ),
      );
      if (mounted) await widget.onChange();
    });
  }
}

class _RemovalReview extends StatefulWidget {
  const _RemovalReview({required this.review, required this.destination});
  final RemovalPreview review;
  final String? destination;

  @override
  State<_RemovalReview> createState() => _RemovalReviewState();
}

class _RemovalReviewState extends State<_RemovalReview> {
  final confirmed = <String>{};

  @override
  Widget build(BuildContext context) {
    final worlds = widget.review.worlds;
    final private = worlds.where((world) => !world.independent);
    final ready = confirmed.length == private.length;
    return AlertDialog(
      title: t.library.trashReview(name: widget.review.name),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: Text(t.common.cancel),
        ),
        FilledButton(
          key: ValueKey(ready),
          style: _destructiveStyle(context),
          onPressed: ready
              ? () => Navigator.pop(context, confirmed.toList())
              : null,
          child: Text(t.library.moveToTrash),
        ),
      ],
      child: SizedBox(
        width: 420,
        child: SingleChildScrollView(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            mainAxisSize: MainAxisSize.min,
            spacing: 8,
            children: [
              Text(t.library.trashNotice),
              if (widget.destination case final name?) ...[
                Text(t.library.independentCopies(name: name)),
                for (final world in worlds.where((w) => w.independent))
                  ListRow(
                    leading: const GlyphIcon(Tabler.world, size: 20),
                    title: Text(world.name),
                    subtitle: world.folder == world.name
                        ? null
                        : Text(world.folder),
                  ),
              ],
              if (private.isNotEmpty) Text(t.library.privateWorlds),
              for (final world in private)
                ChoiceSurface(
                  shape: AppShape.md,
                  fill: context.colorScheme.surfaceContainerHigh,
                  onPressed: () => toggle(world.id),
                  child: ListRow(
                    title: Text(world.name),
                    subtitle: world.folder == world.name
                        ? null
                        : Text(world.folder),
                    trailing: Checkbox(
                      value: confirmed.contains(world.id),
                      onChanged: (_) => toggle(world.id),
                    ),
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }

  void toggle(String id) => setState(() {
    if (!confirmed.remove(id)) confirmed.add(id);
  });
}
