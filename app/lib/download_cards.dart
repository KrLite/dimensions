import 'package:flutter/widgets.dart';
import 'package:prism_ui/prism_ui.dart';

import 'download_manager.dart';
import 'strings.dart';

class PackDownloads extends StatelessWidget {
  const PackDownloads({required this.manager, super.key});

  final DownloadManager manager;

  @override
  Widget build(BuildContext context) {
    final jobs = manager.jobs;
    final active = jobs.where((job) => job.stage.active);
    final current = active.firstOrNull;
    final overall = current == null || current.total == 0
        ? null
        : current.done / current.total;

    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (current != null)
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 0, 16, 16),
            child: _Progress(
              label: t.transfers.overallProgress,
              detail: overall == null ? null : '${(overall * 100).floor()}%',
              value: overall,
            ),
          ),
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

extension on DownloadStage {
  bool get active => switch (this) {
    DownloadStage.queued ||
    DownloadStage.running ||
    DownloadStage.cancelling => true,
    _ => false,
  };
}

class _DownloadCard extends StatelessWidget {
  const _DownloadCard({required this.manager, required this.job});

  final DownloadManager manager;
  final DownloadJob job;

  @override
  Widget build(BuildContext context) {
    final stage = job.stage;
    final name = job.request.name;
    final status = switch (stage) {
      DownloadStage.queued => t.transfers.queued,
      DownloadStage.running =>
        job.total == 0 && job.request is PackInstall && job.file == null
            ? t.transfers.preparing
            : t.transfers.installing,
      DownloadStage.cancelling => t.common.cancelling,
      DownloadStage.cancelled => t.transfers.cancelled,
      DownloadStage.failed => t.transfers.failed,
      DownloadStage.completed => t.transfers.completed,
    };
    return Card(
      inert: true,
      child: Column(
        children: [
          ListRow(
            title: Tooltip(
              message: name,
              child: Text(name, maxLines: 1, overflow: TextOverflow.ellipsis),
            ),
            subtitle: Text(status),
          ),
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 16),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              spacing: 8,
              children: [
                if (job.total > 0 && stage != DownloadStage.completed)
                  Text(
                    t.modpacks.installProgress(
                      done: job.done,
                      total: job.total,
                    ),
                  ),
                if (job.file case final file? when stage.active)
                  _Progress(
                    label: file,
                    filename: true,
                    detail: job.fileTotal == 0
                        ? _size(job.fileDone)
                        : '${_size(job.fileDone)} / ${_size(job.fileTotal)}',
                    value: job.fileTotal == 0
                        ? null
                        : (job.fileDone / job.fileTotal).clamp(0.0, 1.0),
                  ),
                if (job.error case final error?) Text(error),
              ],
            ),
          ),
          if (stage == DownloadStage.cancelling ||
              stage.active && !job.canCancel)
            const SizedBox(height: 16)
          else
            Wrap(
              spacing: 12,
              children: [
                if (stage == DownloadStage.failed ||
                    stage == DownloadStage.cancelled)
                  TextButton(
                    onPressed: () => manager.retry(job),
                    child: Text(t.common.retry),
                  ),
                if (stage.active)
                  TextButton(
                    onPressed: () => manager.cancel(job),
                    child: Text(t.common.cancel),
                  )
                else
                  TextButton(
                    onPressed: () => manager.remove(job),
                    child: Text(t.common.remove),
                  ),
              ],
            ),
        ],
      ),
    );
  }
}

class _Progress extends StatelessWidget {
  const _Progress({
    required this.label,
    required this.detail,
    required this.value,
    this.filename = false,
  });

  final String label;
  final String? detail;
  final double? value;
  final bool filename;

  @override
  Widget build(BuildContext context) => Semantics(
    label: label,
    value: detail,
    excludeSemantics: true,
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: 6,
      children: [
        Wrap(
          alignment: WrapAlignment.spaceBetween,
          spacing: 8,
          children: [
            if (filename)
              Tooltip(
                message: label,
                child: Text(
                  label,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                ),
              )
            else
              Text(label),
            if (detail != null) Text(detail!),
          ],
        ),
        LinearProgressIndicator(value: value),
      ],
    ),
  );
}

String _size(int bytes) {
  const units = ['B', 'KiB', 'MiB', 'GiB'];
  var value = bytes.toDouble();
  var index = 0;
  while (value >= 1024 && index < units.length - 1) {
    value /= 1024;
    index++;
  }
  return '${value.toStringAsFixed(index == 0 ? 0 : 1)} ${units[index]}';
}
