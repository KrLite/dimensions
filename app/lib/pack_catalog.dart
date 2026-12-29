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

class PackCatalog {
  final pages = CatalogCache<List<PackProject>>(const Duration(seconds: 30));
  final versions = CatalogCache<List<PackRelease>>(const Duration(minutes: 1));
  final descriptions = CatalogCache<PackDetails>(const Duration(minutes: 1));
  final filters = CatalogCache<PackFilterOptions>(const Duration(minutes: 10));
}
