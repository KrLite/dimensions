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
  const InstallRequest({required this.name, required this.digest});
  final String name, digest;
}

final class ModInstall extends InstallRequest {
  const ModInstall({
    required super.name,
    required super.digest,
    required this.target,
    required this.project,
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
      (stage == DownloadStage.running && request is PackInstall && _canSignal);
  DownloadStage _stage = DownloadStage.queued;
  PackEvent? _event;
  String? _failure, _cancelError;
  Completer<void>? _ready;
  Future<void>? _ack;
  bool _closed = false;

  DownloadStage get stage => _stage;
  int get done => _event?.done ?? 0;
  int get total => _event?.total ?? 0;
  int get fileDone => _event?.fileDone ?? 0;
  int get fileTotal => _event?.fileTotal ?? 0;
  String? get file => _event?.file;
  String? get error => _failure ?? _cancelError;
  Instance? get instance => _event?.instance;

  bool get _canSignal => !_closed && instance == null && _failure == null;

  void _wakeCancel() {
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

Future<void> _installMod(bool preview, ModInstall request) => installMod(
  id: request.target,
  project: request.project,
  digest: request.digest,
  repair: request.repair,
  preview: preview,
);

class DownloadManager extends ChangeNotifier {
  DownloadManager({
    required this._preview,
    required this._onInstalled,
    required this._onModInstalled,
    this._mod = _installMod,
    required this._onFailure,
    this._install = _installPack,
    this._cancelInstall = cancelPack,
  });

  final bool _preview;
  final void Function(Instance) _onInstalled;
  final void Function(String) _onModInstalled;
  final Future<void> Function(bool, ModInstall) _mod;
  final void Function(DownloadJob) _onFailure;
  final Stream<PackEvent> Function(bool, PackInstall) _install;
  final Future<void> Function() _cancelInstall;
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
    // Rust resets its process-wide cancel flag under PACK before sending init.
    if (job._event == null) {
      final ready = job._ready = Completer<void>();
      await ready.future;
      if (!job._canSignal) return;
    }
    try {
      await Future.sync(_cancelInstall);
    } on String catch (error) {
      job._cancelError = error;
    } on AnyhowException catch (error) {
      job._cancelError = error.message;
    }
    if (job._cancelError != null && job._canSignal) {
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
    if (job.request is PackInstall &&
        instance == null &&
        job.stage != DownloadStage.cancelling) {
      job._failure ??= t.transfers.interrupted;
    }
    if (instance != null || job.request is ModInstall && job.error == null) {
      job._failure = job._cancelError = null;
      job._stage = DownloadStage.completed;
    } else {
      job._stage = job.error == null
          ? DownloadStage.cancelled
          : DownloadStage.failed;
    }
    _remember(job);
    if (_disposed) return;
    try {
      if (instance != null) {
        _onInstalled(instance);
      } else if (job.stage == DownloadStage.failed) {
        _onFailure(job);
      } else if (job.request case ModInstall(:final target)) {
        _onModInstalled(target);
      }
    } finally {
      _pump();
    }
  }

  Future<void> _consume(DownloadJob job) async {
    try {
      // An error or publication is not a close: Rust may still own staging.
      final request = job.request;
      if (request is ModInstall) {
        await _mod(_preview, request);
        return;
      }
      final events = _install(_preview, request as PackInstall).handleError((
        Object error,
      ) {
        job._failure = error is AnyhowException
            ? error.message
            : error as String;
      }, test: (error) => error is String || error is AnyhowException);
      await for (final event in events) {
        if (job.instance != null) continue;
        job._event = event;
        job._wakeCancel();
        if (!_disposed) notifyListeners();
      }
    } on String catch (error) {
      job._failure = error;
    } on AnyhowException catch (error) {
      job._failure = error.message;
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
