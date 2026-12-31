part of 'main.dart';

ButtonStyle _destructiveStyle(BuildContext context) => ButtonStyle.from(
  backgroundColor: context.colorScheme.errorContainer,
  foregroundColor: context.colorScheme.onErrorContainer,
);

extension _InstanceRemoval on _LibraryState {
  Future<RemovalPreview?> _previewRemoval(String id, [String? target]) async {
    RemovalPreview? value;
    await run(() async {
      value = await previewInstanceRemoval(
        preview: _preview,
        id: id,
        target: target,
      );
    });
    return value;
  }

  Future<void> deleteInstance(Instance row) async {
    final initial = await _previewRemoval(row.id);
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
      final next = await _previewRemoval(row.id, target);
      if (!mounted || !widget.visible || !archived || next == null) return;
      review = next;
    }
    final confirmed = await showAppDialog<List<String>>(
      context: context,
      child: _RemovalReview(review: review, destination: destination),
    );
    if (confirmed == null ||
        !mounted ||
        !widget.visible ||
        !archived ||
        widget.locked ||
        !widget.rows.contains(row)) {
      return;
    }
    await run(() async {
      try {
        await pendingWrites.run(
          () => deleteArchivedInstance(
            preview: _preview,
            id: row.id,
            target: review.target,
            fingerprint: review.fingerprint,
            confirmedPrivate: confirmed,
          ),
        );
      } finally {
        // A failed rollback can also leave a recoverable held record.
        archiveMerged = false;
        if (mounted) await widget.onChange();
      }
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
      title: t.library.deleteReview(name: widget.review.name),
      destructive: true,
      padding: const EdgeInsets.fromLTRB(16, 6, 16, 20),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: Text(t.common.cancel),
        ),
        TextButton(
          key: ValueKey(ready),
          onPressed: ready
              ? () => Navigator.pop(context, confirmed.toList())
              : null,
          child: Text(t.library.deletePermanently),
        ),
      ],
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        spacing: 8,
        children: [
          notice(t.library.deleteNotice),
          if (widget.destination case final name?) ...[
            notice(t.library.independentCopies(name: name)),
            for (final world in worlds.where((w) => w.independent))
              ListRow(
                leading: const GlyphIcon(Tabler.world, size: 20),
                title: Text(world.name),
                subtitle: world.folder == world.name
                    ? null
                    : Text(world.folder),
              ),
          ],
          if (private.isNotEmpty) notice(t.library.privateWorlds),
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
    );
  }

  Widget notice(String text) => Padding(
    padding: const EdgeInsets.symmetric(horizontal: 14),
    child: Text(text),
  );

  void toggle(String id) => setState(() {
    if (!confirmed.remove(id)) confirmed.add(id);
  });
}
