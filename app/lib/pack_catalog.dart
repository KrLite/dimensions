import 'dart:async';

import 'src/rust/api.dart';

/// Only public catalog reads are memoized. Archives, installs and credentials
/// never enter these caches. A request in progress is shared until it settles.
class CatalogCache<T> {
  CatalogCache(this.ttl, {this.capacity = 12});
  final Duration ttl;
  final int capacity;
  final _entries = <Object, ({Future<T> value, Stopwatch age})>{};

  Future<T> get(Object key, Future<T> Function() load) {
    final existing = _entries.remove(key);
    if (existing != null && existing.age.elapsed < ttl) {
      _entries[key] = existing;
      return existing.value;
    }
    if (_entries.length >= capacity) _entries.remove(_entries.keys.first);
    final age = Stopwatch();
    final future = Future.sync(load).then(
      (result) {
        age.start();
        return result;
      },
      onError: (Object error, StackTrace trace) {
        if (_entries[key]?.age == age) _entries.remove(key);
        Error.throwWithStackTrace(error, trace);
      },
    );
    _entries[key] = (value: future, age: age);
    return future;
  }
}

typedef CancelArchive = Future<bool> Function(bool preview, String operationId);

/// Owns one native archive stream until it closes. Cancellation is deferred
/// until the stream reveals its operation identity and is sent at most once.
class ArchiveTransfer {
  ArchiveTransfer(
    Stream<PackEvent> events, {
    required this.preview,
    required this._cancel,
  }) {
    events.listen(_event, onError: _error, onDone: _done);
  }

  final bool preview;
  final CancelArchive _cancel;
  final _result = Completer<String>();
  String? _operationId;
  String? _archive;
  Object? _failure;
  StackTrace? _trace;
  bool _cancelRequested = false;
  bool _cancelSent = false;
  bool _published = false;
  bool _first = true;

  Future<String> get result => _result.future;

  void cancel() {
    if (_published || _failure != null || _result.isCompleted) return;
    _cancelRequested = true;
    _sendCancel();
  }

  void _event(PackEvent event) {
    final id = event.operationId;
    if (_first && id == null) {
      _failure ??= 'Invalid archive operation response';
    }
    _first = false;
    if (id != null) {
      if (_operationId == null) {
        _operationId = id;
      } else if (_operationId != id) {
        _failure ??= 'Invalid archive operation response';
      }
    }
    if (event.published == true) {
      final archive = event.archive;
      if (archive == null || archive.isEmpty) {
        _failure ??= 'Invalid archive operation response';
      } else {
        _published = true;
        _archive = archive;
      }
    }
    if (event.failure case final failure?) {
      _failure ??= failure.message;
    }
    _sendCancel();
  }

  void _sendCancel() {
    final id = _operationId;
    if (!_cancelRequested ||
        _cancelSent ||
        _published ||
        _failure != null ||
        id == null) {
      return;
    }
    _cancelSent = true;
    unawaited(_cancel(preview, id).onError((_, _) => false));
  }

  void _error(Object error, StackTrace trace) {
    _failure ??= error;
    _trace ??= trace;
  }

  void _done() {
    if (_result.isCompleted) return;
    final archive = _archive;
    if (_published && archive != null) {
      _result.complete(archive);
      return;
    }
    final failure = _failure ?? 'Archive operation ended without a result';
    _result.completeError(failure, _trace);
  }
}

class PackCatalog {
  final pages = CatalogCache<PackPage>(const Duration(seconds: 30));
  final versions = CatalogCache<List<PackRelease>>(const Duration(minutes: 1));
  final descriptions = CatalogCache<PackDetails>(const Duration(minutes: 1));
  final filters = CatalogCache<PackFilterOptions>(const Duration(minutes: 10));
}
