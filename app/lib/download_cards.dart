import 'dart:ui' show SemanticsRole;

import 'package:flutter/widgets.dart';
import 'package:prism_ui/icons/icons.dart';
import 'package:prism_ui/prism_ui.dart';

import 'download_manager.dart';
import 'edge_fade.dart';
import 'identity.dart';
import 'motion.dart';
import 'pack_media.dart';
import 'strings.dart';
import 'transfer_card.dart';
import 'tabler.dart';

class DownloadProgress extends StatelessWidget {
  const DownloadProgress({super.key, required this.manager});
  final DownloadManager manager;

  Widget _progress(BuildContext context, DownloadJob job) {
    final total = job.total;
    final done = job.done;
    final percent = total == 0 ? null : '${done * 100 ~/ total}%';
    return Semantics(
      container: true,
      excludeSemantics: true,
      label: t.transfers.overallProgress,
      role: percent == null
          ? SemanticsRole.loadingSpinner
          : SemanticsRole.progressBar,
      minValue: percent == null ? null : '0',
      maxValue: percent == null ? null : '100',
      value: percent,
      child: Tooltip(
        message: t.transfers.overallProgress,
        child: Row(
          spacing: 10,
          children: [
            Expanded(
              child: _DownloadBar(value: total == 0 ? null : done / total),
            ),
            if (percent != null)
              Text(percent, style: context.listCaptionStyle, maxLines: 1),
          ],
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: manager,
    builder: (context, _) {
      final job = manager.jobs.where((job) => job.active).firstOrNull;
      final duration = Motion.fadesOnly(context)
          ? const Duration(milliseconds: 100)
          : context.motionDuration(const Duration(milliseconds: 180));
      return SizedBox(
        height: 34,
        child: AnimatedSwitcher(
          key: ValueKey(duration),
          duration: duration,
          switchInCurve: Curves.easeOut,
          switchOutCurve: Curves.easeIn,
          child: job == null ? null : _progress(context, job),
        ),
      );
    },
  );
}

class _DownloadBar extends StatelessWidget {
  const _DownloadBar({required this.value});
  final double? value;

  @override
  Widget build(BuildContext context) => TickerMode(
    enabled: !context.disableAnimations && !Motion.fadesOnly(context),
    child: LinearProgressIndicator(value: value),
  );
}

class PackDownloads extends StatelessWidget {
  const PackDownloads({required this.manager, super.key});

  final DownloadManager manager;

  @override
  Widget build(BuildContext context) {
    final jobs = manager.jobs;
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        for (final job in jobs)
          Padding(
            key: ObjectKey(job),
            padding: const EdgeInsets.only(bottom: 10),
            child: _DownloadCard(manager: manager, job: job),
          ),
      ],
    );
  }
}

extension on DownloadJob {
  bool get active => switch (stage) {
    DownloadStage.queued ||
    DownloadStage.running ||
    DownloadStage.cancelling => true,
    _ => false,
  };

  String get status => switch (stage) {
    DownloadStage.queued => t.transfers.queued,
    DownloadStage.running when file != null => t.modpacks.downloading,
    DownloadStage.running when total == 0 && request is PackInstall =>
      t.transfers.preparing,
    DownloadStage.running => t.transfers.installing,
    DownloadStage.cancelling => t.common.cancelling,
    DownloadStage.cancelled => t.transfers.cancelled,
    DownloadStage.failed => t.transfers.failed,
    DownloadStage.completed => t.transfers.completed,
  };

  String? get count =>
      total > 0 ? t.modpacks.installProgress(done: done, total: total) : null;
  String get bytes => fileTotal == 0
      ? transferSize(fileDone)
      : '${transferSize(fileDone)} / ${transferSize(fileTotal)}';
}

class _DownloadCard extends StatelessWidget {
  const _DownloadCard({required this.manager, required this.job});
  final DownloadManager manager;
  final DownloadJob job;

  void details(BuildContext context) => showAppDialog<void>(
    context: context,
    child: AlertDialog(
      title: t.common.details,
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: Text(t.common.close),
        ),
      ],
      child: ListenableBuilder(
        listenable: manager,
        builder: (context, _) => SelectionArea(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            mainAxisSize: MainAxisSize.min,
            spacing: 8,
            children: [
              Text(job.request.name, style: context.listTitleStyle),
              Text(job.status),
              if (job.count case final count?) Text(count),
              if (job.file case final file?) ...[Text(file), Text(job.bytes)],
              if (job.error case final error?)
                Text(error, style: TextStyle(color: context.colorScheme.error)),
              if (job.request case PackInstall(:final selected)
                  when selected.isNotEmpty) ...[
                Text(t.modpacks.optionalFiles, style: context.listTitleStyle),
                Text(selected.join('\n')),
              ],
            ],
          ),
        ),
      ),
    ),
  );

  @override
  Widget build(BuildContext context) {
    final failed = job.stage == DownloadStage.failed;
    final file = job.active ? job.file : null;
    return TransferCard(
      icon: _DownloadIcon(job: job, preview: manager.preview),
      title: job.request.name,
      status: job.status,
      count: job.count,
      failed: failed,
      onDetails: () => details(context),
      onCancel: job.canCancel ? () => manager.cancel(job) : null,
      body: file == null && job.error == null
          ? null
          : Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              spacing: 8,
              children: [
                if (file != null) ...[
                  _DownloadBar(
                    value: job.fileTotal == 0
                        ? null
                        : (job.fileDone / job.fileTotal).clamp(0.0, 1.0),
                  ),
                  _FileLine(file: file, bytes: job.bytes),
                ],
                if (job.error case final error?)
                  MarqueeLine(error, style: AppTextStyle.footnote.of(context)),
              ],
            ),
      actions: [
        if (!job.active)
          TransferAction(
            t.common.remove,
            Tabler.trash,
            secondary: true,
            onPressed: () => manager.remove(job),
          ),
        if (failed || job.stage == DownloadStage.cancelled)
          TransferAction(
            t.common.retry,
            Tabler.reload,
            onPressed: () => manager.retry(job),
          ),
      ],
    );
  }
}

class _DownloadIcon extends StatefulWidget {
  const _DownloadIcon({required this.job, required this.preview});
  final DownloadJob job;
  final bool preview;

  @override
  State<_DownloadIcon> createState() => _DownloadIconState();
}

class _DownloadIconState extends State<_DownloadIcon> {
  // The card is keyed by job. Keep even a failed lookup stable across progress.
  late final file = switch (widget.job.request.iconUrl) {
    final url? when url.isNotEmpty => PackMedia(
      preview: widget.preview,
    ).file(url, 'icon'),
    _ => null,
  };

  Widget fallback(BuildContext context) {
    final request = widget.job.request;
    if (request case PackInstall(:final icon) when icon.isNotEmpty) {
      return InstanceIcon(
        icon,
        preview: widget.preview,
        size: TransferCard.iconSize,
      );
    }
    final colors = context.colorScheme;
    return ColoredBox(
      color: widget.job.stage == DownloadStage.failed
          ? colors.secondaryContainer
          : colors.primaryContainer,
      child: Center(
        child: GlyphIcon(
          request is PackInstall ? Tabler.box : Tabler.puzzle,
          size: 20,
          color: colors.onPrimaryContainer,
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final pending = file;
    if (pending == null) return fallback(context);
    return FutureBuilder(
      future: pending,
      builder: (context, snapshot) {
        if (snapshot.connectionState != ConnectionState.done) {
          return const SizedBox.shrink();
        }
        final local = snapshot.data;
        return local == null
            ? fallback(context)
            : Image.file(
                local,
                cacheWidth: 192,
                fit: BoxFit.contain,
                excludeFromSemantics: true,
                errorBuilder: (context, _, _) => fallback(context),
              );
      },
    );
  }
}

class _FileLine extends StatelessWidget {
  const _FileLine({required this.file, required this.bytes});
  final String file, bytes;

  @override
  Widget build(BuildContext context) {
    final style = AppTextStyle.footnote
        .of(context)
        .copyWith(color: context.colorScheme.onSurfaceVariant);
    return LayoutBuilder(
      builder: (context, bounds) => Row(
        spacing: 12,
        children: [
          Expanded(child: MarqueeLine(file, style: style)),
          ConstrainedBox(
            constraints: BoxConstraints(maxWidth: bounds.maxWidth * .58),
            child: Text(
              bytes,
              style: style,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
            ),
          ),
        ],
      ),
    );
  }
}

String transferSize(int bytes) {
  const units = ['B', 'KiB', 'MiB', 'GiB'];
  var value = bytes.toDouble();
  var index = 0;
  while (value >= 1024 && index < units.length - 1) {
    value /= 1024;
    index++;
  }
  return '${value.toStringAsFixed(index == 0 ? 0 : 1)} ${units[index]}';
}
