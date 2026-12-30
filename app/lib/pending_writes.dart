/// A window close must not tear down the native bridge during a filesystem
/// transaction. Failed operations still complete their caller's Future.
class PendingWrites {
  int _active = 0;
  bool get busy => _active != 0;

  Future<T> run<T>(Future<T> Function() operation) async {
    _active++;
    try {
      return await operation();
    } finally {
      _active--;
    }
  }
}

/// Coordinates normal window-exit requests while writes are active.
///
/// Concurrent requests await the same prompt, so the application never stacks
/// multiple saving dialogs. Once that prompt closes, each request remains
/// cancelled; a later request may exit after the final write has completed.
class PendingWriteExitBarrier {
  PendingWriteExitBarrier(this.writes);

  final PendingWrites writes;
  Future<void>? _prompt;

  Future<bool> canExit(Future<void> Function() showBusyPrompt) async {
    final visible = _prompt;
    if (!writes.busy && visible == null) return true;
    if (visible != null) {
      await visible;
      return false;
    }

    late final Future<void> current;
    current = Future<void>.sync(showBusyPrompt).whenComplete(() {
      if (identical(_prompt, current)) _prompt = null;
    });
    _prompt = current;
    await current;
    return false;
  }
}

final pendingWrites = PendingWrites();
