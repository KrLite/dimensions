import 'package:flutter/widgets.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge.dart'
    show AnyhowException;
import 'package:prism_ui/icons/icons.dart';
import 'package:prism_ui/prism_ui.dart';

import 'motion.dart';
import 'pending_writes.dart';
import 'src/rust/api.dart';
import 'strings.dart';

typedef EnvironmentReviewLoader = Future<EnvironmentReview> Function({
  required bool preview,
  required String id,
});
typedef ConfigResolver = Future<void> Function({
  required bool preview,
  required String id,
  required String conflictId,
  required bool acceptSession,
});
typedef EnvironmentRestorer = Future<Instance> Function({
  required bool preview,
  required String id,
  required String backupId,
  required String confirmation,
  required String name,
});
typedef RecoveryOpener = Future<void> Function({
  required bool preview,
  required String id,
});

// The bridge returns String errors for the instance, Windows and storage locks.
bool _isBusy(String message) => switch (message) {
  'A game or installation is already active' ||
  'Instance is running' ||
  'Game storage is in use. Finish active tasks before moving it.' => true,
  _ => false,
};

const _clock = Glyph([
  GlyphCircle(12, 12, 9, role: GlyphRole.line),
  GlyphPath('M12 6 V12 L16 15', role: GlyphRole.line),
]);
const _error = Glyph([
  GlyphCircle(12, 12, 9, role: GlyphRole.line),
  GlyphPath('M12 7 V13 M12 16 V16.5', role: GlyphRole.line),
]);
const _retry = Glyph([
  GlyphPath('M20 10 A8 8 0 1 0 19 16 M20 4 V10 H14', role: GlyphRole.line),
]);
const _restore = Glyph([
  GlyphPath(
    'M4 10 A8 8 0 1 1 5 16 M4 4 V10 H10 M12 8 V12 L15 14',
    role: GlyphRole.line,
  ),
]);
const _folder = Glyph([
  GlyphPath(
    'M3 6 Q3 4 5 4 H9 L12 7 H19 Q21 7 21 9 V18 Q21 20 19 20 H5 Q3 20 3 18 Z M3 10 H21',
    role: GlyphRole.line,
  ),
]);
const _useFile = Glyph([
  GlyphPath('M4 12 H16 M11 7 L16 12 L11 17 M20 5 V19', role: GlyphRole.line),
]);

class EnvironmentRecovery extends StatefulWidget {
  const EnvironmentRecovery({
    super.key,
    required this.preview,
    required this.id,
    required this.writable,
    required this.onChanged,
    this.loadReview = environmentReview,
    this.resolveConflict = resolveConfig,
    this.restoreBackup = restoreEnvironment,
    this.openRetained = openRecovery,
  });

  final bool preview;
  final String id;
  final bool writable;
  final Future<void> Function([String? selected]) onChanged;
  final EnvironmentReviewLoader loadReview;
  final ConfigResolver resolveConflict;
  final EnvironmentRestorer restoreBackup;
  final RecoveryOpener openRetained;

  @override
  State<EnvironmentRecovery> createState() => _EnvironmentRecoveryState();
}

class _EnvironmentRecoveryState extends State<EnvironmentRecovery> {
  late Future<EnvironmentReview> review = _load();
  bool writing = false;
  Object? actionError;

  Future<EnvironmentReview> _load() =>
      widget.loadReview(preview: widget.preview, id: widget.id);

  void reload() => setState(() {
    actionError = null;
    review = _load();
  });

  Future<void> run(Future<void> Function() action) async {
    if (writing) return;
    setState(() {
      writing = true;
      actionError = null;
    });
    try {
      await action();
    } catch (error) {
      if (mounted) setState(() => actionError = error);
    } finally {
      if (mounted) setState(() => writing = false);
    }
  }

  Future<void> resolve(ConfigConflict conflict, bool acceptSession) => run(
    () => pendingWrites.run(() async {
      await widget.resolveConflict(
        preview: widget.preview,
        id: widget.id,
        conflictId: conflict.id,
        acceptSession: acceptSession,
      );
      await widget.onChanged();
      if (mounted) reload();
    }),
  );

  Future<void> restore(EnvironmentBackup backup) async {
    final intent = await showAppDialog<_RestoreIntent>(
      context: context,
      child: _RestoreDialog(backup),
    );
    if (intent == null || !mounted || !widget.writable) return;
    await run(
      () => pendingWrites.run(() async {
        final created = await widget.restoreBackup(
          preview: widget.preview,
          id: widget.id,
          backupId: backup.backupId,
          confirmation: intent.confirmation,
          name: intent.name,
        );
        await widget.onChanged(created.id);
        if (mounted) Navigator.pop(context);
      }),
    );
  }

  Future<void> open() =>
      run(() => widget.openRetained(preview: widget.preview, id: widget.id));

  @override
  Widget build(BuildContext context) => FutureBuilder<EnvironmentReview>(
    future: review,
    builder: (context, snapshot) {
      // FutureBuilder retains the previous result while a new review loads.
      final loading = snapshot.connectionState != ConnectionState.done;
      final error = loading ? null : actionError ?? snapshot.error;
      final message = error is AnyhowException
          ? error.message
          : error?.toString();
      final busy = message != null && _isBusy(message);
      final colors = context.colorScheme;
      final fade = Motion.fadesOnly(context);
      final body = loading
          ? Center(
              child: TickerMode(
                enabled: !fade && !context.disableAnimations,
                child: AppActivity(
                  size: 22,
                  semanticLabel: t.library.loadingRecovery,
                ),
              ),
            )
          : message != null
          ? _Problem(detail: busy ? null : message)
          : _Review(
              value: snapshot.requireData,
              writable: widget.writable && !writing,
              resolve: resolve,
              restore: restore,
              open: writing ? null : open,
            );
      return AlertDialog(
        title: t.library.environmentRecovery,
        actions: [
          TextButton.icon(
            key: ValueKey(writing),
            onPressed: writing ? null : () => Navigator.pop(context),
            icon: const GlyphIcon(Glyphs.close),
            label: Text(t.common.close),
          ),
          if (message != null)
            TextButton.icon(
              // Refresh the evidence, never replay a write or its confirmation.
              onPressed: reload,
              style: busy
                  ? null
                  : ButtonStyle.from(
                      foregroundColor: colors.onSurface,
                      backgroundColor: colors.surfaceContainerHighest,
                    ),
              icon: const GlyphIcon(_retry),
              label: Text(t.common.retry),
            ),
        ],
        child: fade
            ? body
            : MotionSize(
                duration: const Duration(milliseconds: 180),
                child: body,
              ),
      );
    },
  );
}

class _Problem extends StatefulWidget {
  const _Problem({required this.detail});

  final String? detail;

  @override
  State<_Problem> createState() => _ProblemState();
}

class _ProblemState extends State<_Problem> {
  bool expanded = false;

  @override
  Widget build(BuildContext context) {
    final colors = context.colorScheme;
    final busy = widget.detail == null;
    return Padding(
      padding: const EdgeInsets.only(top: 8),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: 6,
        children: [
          Semantics(
            liveRegion: true,
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              spacing: 10,
              children: [
                GlyphIcon(
                  busy ? _clock : _error,
                  color: busy ? colors.onSurfaceVariant : colors.error,
                  size: 20,
                ),
                Expanded(
                  child: Text(
                    busy ? t.library.recoveryBusy : t.library.recoveryFailed,
                    style: AppTextStyle.subheadline
                        .of(context, emphasized: true)
                        .copyWith(color: colors.onSurface),
                  ),
                ),
              ],
            ),
          ),
          if (busy)
            Padding(
              padding: const EdgeInsetsDirectional.only(start: 30),
              child: Text(t.library.recoveryRetryHint),
            )
          else ...[
            Semantics(
              expanded: expanded,
              child: TextButton.icon(
                onPressed: () => setState(() => expanded = !expanded),
                style: ButtonStyle.from(
                  foregroundColor: colors.onSurfaceVariant,
                ),
                icon: GlyphIcon(
                  expanded ? Glyphs.chevronDown : Glyphs.chevronForward,
                  size: 16,
                ),
                label: Text(t.common.details),
              ),
            ),
            if (expanded)
              SelectionArea(
                child: Text(
                  widget.detail!,
                  style: AppTextStyle.footnote.of(context),
                ),
              ),
          ],
        ],
      ),
    );
  }
}

class _Review extends StatelessWidget {
  const _Review({
    required this.value,
    required this.writable,
    required this.resolve,
    required this.restore,
    required this.open,
  });

  final EnvironmentReview value;
  final bool writable;
  final Future<void> Function(ConfigConflict conflict, bool acceptSession)
  resolve;
  final Future<void> Function(EnvironmentBackup backup) restore;
  final Future<void> Function()? open;

  @override
  Widget build(BuildContext context) {
    if (value.backups.isEmpty &&
        value.conflicts.isEmpty &&
        value.retained.isEmpty) {
      return Text(t.library.noRecoveryData);
    }
    final heading = AppTextStyle.subheadline.of(context, emphasized: true);
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: 10,
      children: [
        if (value.conflicts.isNotEmpty) ...[
          Text(t.library.configConflicts, style: heading),
          for (final conflict in value.conflicts)
            _ReviewItem(
              title: conflict.path,
              description:
                  '${t.library.currentFile}: '
                  '${conflict.current ?? t.library.missingFile}\n'
                  '${t.library.gameFile}: ${conflict.session}',
              actions: [
                TextButton.icon(
                  onPressed: writable ? () => resolve(conflict, false) : null,
                  icon: const GlyphIcon(Glyphs.check),
                  label: Text(t.library.keepCurrent),
                ),
                TextButton.icon(
                  onPressed: writable ? () => resolve(conflict, true) : null,
                  icon: const GlyphIcon(_useFile),
                  label: Text(t.library.useGameFile),
                ),
              ],
            ),
        ],
        if (value.backups.isNotEmpty) ...[
          Text(t.library.environmentBackups, style: heading),
          for (final backup in value.backups)
            _ReviewItem(
              title: backup.loader.isEmpty
                  ? backup.version
                  : '${backup.version} · ${backup.loader}',
              description: t.library.backupSummary(
                fileCount: backup.fileCount,
                size: _fileSize(backup.totalBytes),
              ),
              actions: [
                TextButton.icon(
                  onPressed: writable ? () => restore(backup) : null,
                  icon: const GlyphIcon(_restore),
                  label: Text(t.common.restore),
                ),
              ],
            ),
        ],
        if (value.retained.isNotEmpty)
          _ReviewItem(
            title: t.library.retainedFiles,
            description: value.retained.join('\n'),
            actions: [
              TextButton.icon(
                onPressed: open,
                icon: const GlyphIcon(_folder),
                label: Text(t.common.openFolder),
              ),
            ],
          ),
      ],
    );
  }
}

class _ReviewItem extends StatelessWidget {
  const _ReviewItem({
    required this.title,
    required this.description,
    required this.actions,
  });

  final String title;
  final String description;
  final List<TextButton> actions;

  @override
  Widget build(BuildContext context) => Container(
    decoration: BoxDecoration(
      color: context.colorScheme.surfaceContainerHighest,
      borderRadius: BorderRadius.circular(12),
    ),
    padding: const EdgeInsets.fromLTRB(12, 12, 12, 4),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: 4,
      children: [
        Text(title, style: context.listTitleStyle),
        Text(description, style: AppTextStyle.footnote.of(context)),
        Wrap(
          key: ValueKey(actions.first.onPressed != null),
          alignment: WrapAlignment.end,
          spacing: 4,
          children: actions,
        ),
      ],
    ),
  );
}

String _fileSize(BigInt bytes) {
  if (bytes < BigInt.from(1024)) return '$bytes B';
  const units = ['KiB', 'MiB', 'GiB', 'TiB'];
  var size = bytes.toDouble() / 1024;
  var unit = 0;
  while (size >= 1024 && unit < units.length - 1) {
    size /= 1024;
    unit++;
  }
  return '${size.toStringAsFixed(1)} ${units[unit]}';
}

typedef _RestoreIntent = ({String name, String confirmation});

class _RestoreDialog extends StatefulWidget {
  const _RestoreDialog(this.backup);

  final EnvironmentBackup backup;

  @override
  State<_RestoreDialog> createState() => _RestoreDialogState();
}

class _RestoreDialogState extends State<_RestoreDialog> {
  final name = TextEditingController();
  final confirmation = TextEditingController();

  @override
  void dispose() {
    name.dispose();
    confirmation.dispose();
    super.dispose();
  }

  void changed(String _) => setState(() {});

  @override
  Widget build(BuildContext context) {
    final backup = widget.backup;
    final valid =
        name.text.trim().isNotEmpty && confirmation.text == backup.confirmation;
    return AlertDialog(
      title: t.library.restoreEnvironmentCopy,
      hasFields: true,
      actions: [
        TextButton.icon(
          onPressed: () => Navigator.pop(context),
          icon: const GlyphIcon(Glyphs.close),
          label: Text(t.common.cancel),
        ),
        TextButton.icon(
          key: ValueKey(valid),
          onPressed: valid
              ? () => Navigator.pop<_RestoreIntent>(context, (
                  name: name.text.trim(),
                  confirmation: confirmation.text,
                ))
              : null,
          icon: const GlyphIcon(_restore),
          label: Text(t.common.restore),
        ),
      ],
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: 12,
        children: [
          Text(t.library.restoreEnvironmentWarning),
          TextField(
            controller: name,
            autofocus: true,
            decoration: InputDecoration(hintText: t.common.instanceName),
            onChanged: changed,
          ),
          Text(
            t.library.restoreConfirmation(confirmation: backup.confirmation),
          ),
          TextField(
            controller: confirmation,
            decoration: InputDecoration(hintText: t.library.confirmation),
            onChanged: changed,
          ),
        ],
      ),
    );
  }
}
