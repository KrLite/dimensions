import 'dart:async';
import 'dart:collection';

import 'package:flutter/foundation.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge.dart'
    show AnyhowException;

import 'pending_writes.dart';
import 'src/rust/api.dart';
import 'strings.dart';

@immutable
sealed class InstallRequest {
  const InstallRequest({
    required this.name,
    required this.digest,
    this.iconUrl,
  });
  final String name, digest;
  final String? iconUrl;
}

final class ModInstall extends InstallRequest {
  const ModInstall({
    required super.name,
    required super.digest,
    required this.target,
    required this.project,
    super.iconUrl,
    this.repair,
  });
  final String target, project;
  final String? repair;
}

final class PackInstall extends InstallRequest {
  PackInstall({
    required this.path,
    required super.digest,
    required super.name,
    required this.group,
    required this.icon,
    super.iconUrl,
    required Iterable<String> selected,
  }) : selected = List.unmodifiable(selected);

  final String path, group, icon;
  final List<String> selected;
}

enum DownloadStage { queued, running, cancelling, cancelled, failed, completed }

final class DownloadJob {
  DownloadJob._(this.request);

  final InstallRequest request;
  bool get canCancel =>
      stage == DownloadStage.queued ||
      (stage == DownloadStage.running && _canSignal);
  DownloadStage _stage = DownloadStage.queued;
  PackEvent? _event;
  OperationFailure? _operationFailure;
  String? _streamError, _cancelError, _operationId;
  Completer<void>? _ready;
  Future<void>? _ack;
  bool _closed = false, _published = false;

  DownloadStage get stage => _stage;
  int get done => _event?.done ?? 0;
  int get total => _event?.total ?? 0;
  int get fileDone => _event?.fileDone ?? 0;
  int get fileTotal => _event?.fileTotal ?? 0;
  String? get file => _event?.file;
  String? get archive => _event?.archive;
  String? get operationId => _operationId;
  OperationFailure? get failure => _operationFailure;
  String? get error => _operationFailure?.category == 'cancelled'
      ? null
      : _operationFailure?.message ?? _streamError ?? _cancelError;
  Instance? get instance => _event?.instance;

  bool get _canSignal =>
      !_closed &&
      !_published &&
      _operationFailure == null &&
      _streamError == null;

  void _wakeCancel() {
    if (_operationId == null && _canSignal) return;
    _ready?.complete();
    _ready = null;
  }
}

Stream<PackEvent> _installPack(bool preview, PackInstall request) =>
    installPack(
      preview: preview,
      path: request.path,
      digest: request.digest,
      name: request.name,
      group: request.group,
      icon: request.icon,
      selected: request.selected,
    );

Stream<PackEvent> _installMod(bool preview, ModInstall request) => installMod(
  id: request.target,
  project: request.project,
  digest: request.digest,
  repair: request.repair,
  preview: preview,
);

class DownloadManager extends ChangeNotifier {
  DownloadManager({
    required this.preview,
    required this._onInstalled,
    required this._onModInstalled,
    this._mod = _installMod,
    required this._onFailure,
    this._install = _installPack,
    this._cancelInstall = cancelOperation,
  });

  final bool preview;
  final void Function(Instance) _onInstalled;
  final void Function(String) _onModInstalled;
  final Stream<PackEvent> Function(bool, ModInstall) _mod;
  final void Function(DownloadJob) _onFailure;
  final Stream<PackEvent> Function(bool, PackInstall) _install;
  final Future<bool> Function({
    required bool preview,
    required String operationId,
  })
  _cancelInstall;
  final _jobs = <DownloadJob>[];
  final _history = Queue<DownloadJob>();
  late final List<DownloadJob> jobs = UnmodifiableListView(_jobs);
  DownloadJob? _active;
  bool _disposed = false;

  bool get busy => _jobs.length != _history.length;

  DownloadJob enqueue(InstallRequest request) {
    final job = DownloadJob._(request);
    _jobs.add(job);
    _pump();
    return job;
  }

  DownloadJob? retry(DownloadJob job) {
    if (job.stage != DownloadStage.failed &&
        job.stage != DownloadStage.cancelled) {
      return null;
    }
    if (!_forget(job)) return null;
    return enqueue(job.request);
  }

  void remove(DownloadJob job) {
    if (_forget(job)) notifyListeners();
  }

  bool _forget(DownloadJob job) {
    if (!_history.remove(job)) return false;
    return _jobs.remove(job);
  }

  void _remember(DownloadJob job) {
    // A queued cancellation can finish before a much older running job.
    _history.addLast(job);
    if (_history.length > 20) _jobs.remove(_history.removeFirst());
  }

  Future<void> cancel(DownloadJob job) async {
    if (job.stage == DownloadStage.queued && _jobs.contains(job)) {
      job._stage = DownloadStage.cancelled;
      _remember(job);
      notifyListeners();
      return;
    }
    if (_active != job) return;
    if (job.canCancel) {
      job._stage = DownloadStage.cancelling;
      job._cancelError = null;
      job._ack = _signalCancel(job);
      notifyListeners();
    }
    await job._ack;
  }

  Future<void> _signalCancel(DownloadJob job) async {
    // The first event identifies the exact native operation to cancel.
    if (job._operationId == null) {
      final ready = job._ready = Completer<void>();
      await ready.future;
      if (!job._canSignal) return;
    }
    final operationId = job._operationId;
    if (!job._canSignal || operationId == null) return;
    var accepted = false;
    try {
      accepted = await _cancelInstall(
        preview: preview,
        operationId: operationId,
      );
    } on String catch (error) {
      job._cancelError = error;
    } on AnyhowException catch (error) {
      job._cancelError = error.message;
    }
    if (!accepted && job._canSignal) {
      job._stage = DownloadStage.running;
      job._ack = null;
      if (!_disposed) notifyListeners();
    }
  }

  void _pump() {
    if (_disposed) return;
    if (_active == null) {
      for (final job in _jobs) {
        if (job.stage != DownloadStage.queued) continue;
        _active = job;
        job._stage = DownloadStage.running;
        unawaited(_run(job));
        break;
      }
    }
    notifyListeners();
  }

  Future<void> _run(DownloadJob job) async {
    await pendingWrites.run(() => _consume(job));
    _active = null;
    final instance = job.instance;
    if (!job._published &&
        job._operationFailure == null &&
        job._streamError == null) {
      job._streamError = t.transfers.interrupted;
    }
    if (job._published) {
      job._operationFailure = null;
      job._streamError = job._cancelError = null;
      job._stage = DownloadStage.completed;
    } else if (job._operationFailure?.category == 'cancelled') {
      job._cancelError = null;
      job._stage = DownloadStage.cancelled;
    } else {
      job._stage = DownloadStage.failed;
    }
    _remember(job);
    if (_disposed) return;
    try {
      if (job._published && instance != null) {
        _onInstalled(instance);
      } else if (job._published && job.request is ModInstall) {
        _onModInstalled((job.request as ModInstall).target);
      } else if (job.stage == DownloadStage.failed) {
        _onFailure(job);
      }
    } finally {
      _pump();
    }
  }

  Future<void> _consume(DownloadJob job) async {
    try {
      // A terminal event is not a close: Rust may still own staging.
      final request = job.request;
      final events = request is ModInstall
          ? _mod(preview, request)
          : _install(preview, request as PackInstall);
      await for (final event in events) {
        if (job._published || job._operationFailure != null) continue;
        job._event = event;
        job._operationId ??= event.operationId;
        if (event.published == true) {
          job._published = true;
          job._streamError = job._cancelError = null;
        } else if (event.failure case final failure?) {
          job._operationFailure = failure;
          job._streamError = null;
        }
        job._wakeCancel();
        if (!_disposed) notifyListeners();
      }
    } on String catch (error) {
      if (!job._published && job._operationFailure == null) {
        job._streamError = error;
      }
    } on AnyhowException catch (error) {
      if (!job._published && job._operationFailure == null) {
        job._streamError = error.message;
      }
    } finally {
      job._closed = true;
      job._wakeCancel();
      // A delayed cancel must never reach the next owner of PACK.
      await job._ack;
    }
  }

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }
}
