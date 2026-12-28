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

final pendingWrites = PendingWrites();
