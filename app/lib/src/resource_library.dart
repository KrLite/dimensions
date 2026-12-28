enum ResourceKind { instances, worlds, servers }

typedef ResourceAnchor = ({String id, double offset});

final class ResourceListState {
  ResourceListState._(this.kind);

  final ResourceKind kind;
  String query = '';
  String? filter;
  final selection = <String>{};
  ResourceAnchor? anchor;

  static final _spaces = RegExp(r'\s+');

  /// Each word can match a different field. A null filter admits all rows.
  Iterable<T> visible<T>(
    Iterable<T> rows, {
    required Iterable<String?> Function(T row) fields,
    required bool Function(T row, String filter) matchesFilter,
  }) {
    final key = filter;
    final text = query.trim().toLowerCase();
    if (key == null && text.isEmpty) return rows;
    final words = text.isEmpty ? const <String>[] : text.split(_spaces);
    return rows.where((row) {
      if (key != null && !matchesFilter(row, key)) return false;
      if (words.isEmpty) return true;
      final values = fields(row);
      return words.every(
        (word) => values.any(
          (value) => value?.toLowerCase().contains(word) ?? false,
        ),
      );
    });
  }

  ResourceListState _snapshot() => ResourceListState._(kind).._restore(this);

  void _restore(ResourceListState saved) {
    query = saved.query;
    filter = saved.filter;
    selection
      ..clear()
      ..addAll(saved.selection);
    anchor = saved.anchor;
  }

  void _retain(bool Function(String id) exists) {
    selection.retainWhere(exists);
    final saved = anchor;
    if (saved != null && !exists(saved.id)) anchor = null;
  }
}

enum LibrarySessionPhase { preparing, running, failed }

/// Bind callbacks to this attempt, not to a fresh lookup by ID after an await.
final class LibrarySession {
  LibrarySession._(this.id, this._snapshot);

  final String id;
  ResourceListState? _snapshot;
  ResourceKind? get source => _snapshot?.kind;
  LibrarySessionPhase _phase = LibrarySessionPhase.preparing;
  LibrarySessionPhase get phase => _phase;
  String? _failure;
  String? get failure => _failure;
}

final class ResourceLibraryState {
  final _lists = {
    for (final kind in ResourceKind.values) kind: ResourceListState._(kind),
  };
  ResourceListState operator [](ResourceKind kind) => _lists[kind]!;

  final _sessions = <String, LibrarySession>{};
  Iterable<LibrarySession> get sessions => _sessions.values;
  LibrarySession? session(String id) => _sessions[id];

  /// The launcher page beneath the focused game. Null means home.
  ResourceKind? get section => _section;
  ResourceKind? _section;
  LibrarySession? get focused => _focused;
  LibrarySession? _focused;

  void show(ResourceKind? section) {
    _focused = null;
    _section = section;
  }

  /// Closing, unlike switching, invalidates even returns after a later reopen.
  void closeLibrary([ResourceKind? section]) {
    if (section == null || section == _section) _section = null;
    for (final session in sessions) {
      if (section == null || section == session.source) session._snapshot = null;
    }
  }

  /// Use membership in the full refreshed data, not just the visible rows.
  void refresh(ResourceKind kind, bool Function(String id) exists) {
    this[kind]._retain(exists);
    for (final session in sessions) {
      if (session.source == kind) session._snapshot!._retain(exists);
    }
  }

  LibrarySession startSession(String id, {bool focus = true}) {
    final kind = _section;
    return _register(id, kind == null ? null : this[kind]._snapshot(), focus);
  }

  LibrarySession _register(
    String id,
    ResourceListState? snapshot,
    bool focus, [
    LibrarySession? replacing,
  ]) {
    final existing = _sessions[id];
    if (existing != null && existing != replacing) {
      throw StateError('Session already open: $id');
    }
    if (replacing != null && replacing.id != id) _sessions.remove(replacing.id);
    final session = LibrarySession._(id, snapshot);
    _sessions[id] = session;
    if (focus) _focused = session;
    return session;
  }

  bool _current(LibrarySession session) => _sessions[session.id] == session;
  bool _live(LibrarySession session) =>
      _current(session) && session.failure == null;

  bool focusSession(LibrarySession session) {
    if (!_current(session)) return false;
    _focused = session;
    return true;
  }

  bool markRunning(LibrarySession session) {
    if (!_current(session) || session.phase != LibrarySessionPhase.preparing) {
      return false;
    }
    session._phase = LibrarySessionPhase.running;
    return true;
  }

  bool fail(LibrarySession session, String failure) {
    if (!_live(session)) return false;
    session._failure = failure;
    session._phase = LibrarySessionPhase.failed;
    return true;
  }

  LibrarySession? retry(LibrarySession session, {String? newId}) {
    if (!_current(session) || session.failure == null) return null;
    return _register(
      newId ?? session.id,
      session._snapshot,
      _focused == session,
      session,
    );
  }

  /// Normal exit or confirmed cancellation. A failure keeps its tab instead.
  bool finish(LibrarySession session) {
    if (!_live(session)) return false;
    _close(session);
    return true;
  }

  bool dismissFailure(LibrarySession session) {
    if (!_current(session) || session.failure == null) return false;
    _close(session);
    return true;
  }

  void _close(LibrarySession session) {
    _sessions.remove(session.id);
    if (_focused != session) return;
    final saved = session._snapshot;
    show(saved?.kind);
    if (saved != null) this[saved.kind]._restore(saved);
  }
}
