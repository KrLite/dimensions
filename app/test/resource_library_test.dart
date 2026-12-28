import 'dart:async';
import 'dart:io';

import 'package:dimensions/panorama.dart';
import 'package:dimensions/src/resource_library.dart';
import 'package:dimensions/src/rust/frb_generated.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Artwork extends Fake implements RustLibApi {
  final requests = <Completer<List<String>>>[];

  @override
  Future<List<String>> crateApiPanorama({
    required String version,
    required bool preview,
  }) {
    final request = Completer<List<String>>();
    requests.add(request);
    return request.future;
  }
}

void main() {
  const instances = ResourceKind.instances;
  const worlds = ResourceKind.worlds;
  const servers = ResourceKind.servers;
  late ResourceLibraryState library;

  setUp(() => library = ResourceLibraryState());

  test('switching sections keeps independent state even for equal IDs', () {
    for (final kind in ResourceKind.values) {
      library.show(kind);
      library[kind]
        ..query = 'query ${kind.name}'
        ..filter = kind.name
        ..selection.addAll({'shared', kind.name})
        ..anchor = (id: 'shared', offset: kind.index + 0.5);
    }
    library.show(null);
    for (final kind in [worlds, instances, servers]) {
      library.show(kind);
      final list = library[kind];
      expect(list.query, 'query ${kind.name}');
      expect(list.filter, kind.name);
      expect(list.selection, {'shared', kind.name});
      expect(list.anchor, (id: 'shared', offset: kind.index + 0.5));
    }
  });

  test('search combines words across nullable fields with a filter', () {
    final rows = [
      (name: 'North', version: '1.21', loader: 'Fabric', archived: false),
      (name: 'North', version: '1.21', loader: 'Fabric', archived: true),
      (name: 'North', version: '1.21', loader: null, archived: false),
      (name: 'North', version: '1.20', loader: 'Fabric', archived: false),
    ];
    final list = library[instances]
      ..filter = 'active'
      ..query = '  fabRIC  1.21\tNOR ';
    final matches = list.visible(
      rows,
      fields: (row) => [row.name, row.loader, row.version],
      matchesFilter: (row, key) => row.archived == (key == 'archived'),
    );
    list.query = 'later';
    expect(matches, [rows.first]);
  });

  test('offline servers remain searchable by address and display name', () {
    final rows = [
      (name: '北境', address: 'play.example:25565', status: 'offline'),
      (name: '北境', address: 'test.example:25565', status: 'unknown'),
    ];
    final list = library[servers];
    Iterable<String> names() => list
        .visible(
          rows,
          fields: (row) => [row.name, row.address],
          matchesFilter: (row, key) => row.status == key,
        )
        .map((row) => row.address);

    list.query = '   ';
    expect(names(), ['play.example:25565', 'test.example:25565']);
    list.filter = 'offline';
    expect(names(), ['play.example:25565']);
    list
      ..filter = null
      ..query = '北境 TEST.';
    expect(names(), ['test.example:25565']);
  });

  test('refresh prunes only missing IDs, including in failed returns', () {
    library.show(worlds);
    final list = library[worlds]
      ..query = 'cave'
      ..filter = 'private'
      ..selection.addAll({'old', 'keep'})
      ..anchor = (id: 'old', offset: 14.5);
    library[servers].selection.add('old');
    final game = library.startSession('a');
    library.fail(game, 'crash');
    list.anchor = (id: 'keep', offset: -3.25);
    library.refresh(worlds, {'other', 'keep'}.contains);
    expect(list.selection, {'keep'});
    expect(list.anchor, (id: 'keep', offset: -3.25));
    expect(library[servers].selection, {'old'});
    library.refresh(worlds, {'old', 'keep'}.contains);
    library.finish(library.retry(game)!);
    expect(list.selection, {'keep'});
    expect(list.anchor, isNull);
    expect(list.query, 'cave');
    expect(list.filter, 'private');
    library.refresh(worlds, <String>{}.contains);
    expect(list.selection, isEmpty);
  });

  test('concurrent games restore their own launch, not the last tab', () {
    library.show(instances);
    final list = library[instances]
      ..query = 'one'
      ..filter = 'pinned'
      ..selection.add('a')
      ..anchor = (id: 'a', offset: 5.75);
    final first = library.startSession('one');
    library.markRunning(first);
    library.show(instances);
    list
      ..query = 'two'
      ..filter = null
      ..selection.clear()
      ..selection.add('b')
      ..anchor = null;
    final second = library.startSession('two');
    library.show(servers);
    library[servers].query = 'local';
    library.focusSession(first);
    expect(library.finish(first), isTrue);
    expect(library.focused, isNull);
    expect(library.section, instances);
    expect(list.query, 'one');
    expect(list.filter, 'pinned');
    expect(list.selection, {'a'});
    expect(list.anchor, (id: 'a', offset: 5.75));
    expect(library[servers].query, 'local');
    library.focusSession(second);
    expect(library.finish(second), isTrue); // Cancelled during preparation.
    expect(list.query, 'two');
    expect(list.filter, isNull);
    expect(list.selection, {'b'});
    expect(list.anchor, isNull);
    expect(library.sessions, isEmpty);
  });

  testWidgets('same-tab return restores the retained viewport only once', (
    tester,
  ) async {
    library.show(worlds);
    final scroll = ScrollController(keepScrollOffset: false);
    addTearDown(scroll.dispose);
    final ids = List.generate(40, (i) => 'world-$i');
    Future<void> show() => tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Visibility(
          visible: library.focused == null,
          maintainState: true,
          child: ResourceRows(
            list: library[worlds],
            ids: ids,
            scroll: scroll,
            builder: (_, index) => Text(ids[index]),
          ),
        ),
      ),
    );

    await show();
    final position = scroll.position;
    for (final origin in [0.0, 311.5]) {
      scroll.jumpTo(origin);
      final game = library.startSession('game');
      library.markRunning(game);
      await show();
      library.show(worlds);
      await show();
      scroll.jumpTo(780);
      await show();
      expect(scroll.offset, 780);
      library.focusSession(game);
      await show();
      library.finish(game);
      await show();
      expect(scroll.position, same(position));
      expect(scroll.offset, origin);
      scroll.jumpTo(490);
      await show();
      expect(scroll.offset, 490);
    }
  });

  testWidgets('panorama retries only on resume or renewed visibility', (
    tester,
  ) async {
    final api = _Artwork();
    RustLib.initMock(api: api);
    addTearDown(RustLib.dispose);
    const fallback = Key('fallback');
    Future<void> show({bool visible = true}) => tester.pumpWidget(
      TickerMode(
        enabled: visible,
        child: MediaQuery(
          data: const MediaQueryData(disableAnimations: true),
          child: Panorama(
            version: 'offline',
            preview: true,
            transient: true,
            fallback: const SizedBox(key: fallback),
          ),
        ),
      ),
    );
    Future<void> supply(String path, int height) async {
      final image = await tester.runAsync(
        () => createTestImage(height: height),
      );
      final key = await ResizeImage(
        FileImage(File(path)),
        width: 512,
      ).obtainKey(ImageConfiguration.empty);
      imageCache.putIfAbsent(
        key,
        () => OneFrameImageStreamCompleter(
          Future.value(ImageInfo(image: image!)),
        ),
      );
      api.requests.last.complete(List.filled(6, path));
      await tester.pumpAndSettle();
    }

    const dwell = Duration(milliseconds: 450);
    await show();
    await tester.pump(dwell);
    api.requests.single.completeError('offline');
    await tester.pump();
    await show();
    await tester.pump(dwell);
    expect(api.requests, hasLength(1));
    expect(find.byKey(fallback), findsOneWidget);

    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await tester.pump(dwell);
    expect(api.requests, hasLength(2));
    await supply('malformed', 2);
    expect(find.byKey(fallback), findsOneWidget);
    await show(visible: false);
    await tester.pump(dwell);
    expect(api.requests, hasLength(2));
    await show();
    await tester.pump(dwell);
    expect(api.requests, hasLength(3));
    await supply('square', 1);
    expect(find.byKey(fallback), findsNothing);
    expect(find.byType(CustomPaint), findsOneWidget);
  });

  test('background events never navigate or roll back newer edits', () {
    library.show(worlds);
    final game = library.startSession('a');
    library.show(worlds);
    library[worlds].query = 'new';
    library.markRunning(game);
    expect(library.focused, isNull);
    final other = library.startSession('b');
    library.fail(game, 'crash');
    final retry = library.retry(game, newId: 'c')!;
    expect(library.session('a'), isNull);
    expect(library.session('c'), same(retry));
    library.finish(retry);
    expect(library.focused, same(other));
    expect(library[worlds].query, 'new');
    library.show(servers);
    library.finish(other);
    expect(library.section, servers);
    expect(library.focused, isNull);
  });

  test('a failed tab survives late events; same-ID retry owns its return', () {
    library.show(servers);
    library[servers].selection.add('offline');
    final first = library.startSession('s');
    expect(library.fail(first, 'offline'), isTrue);
    expect(first.phase, LibrarySessionPhase.failed);
    expect(first.failure, 'offline');
    expect(library.finish(first), isFalse);
    expect(library.focused, same(first));
    library.show(worlds);
    library[servers].selection.clear();
    library.focusSession(first);
    final next = library.retry(first)!;
    expect(library.focused, same(next));
    expect(next.phase, LibrarySessionPhase.preparing);
    expect(next.failure, isNull);
    expect(library.retry(first), isNull);
    expect(library.markRunning(first), isFalse);
    expect(library.fail(first, 'late'), isFalse);
    expect(library.dismissFailure(first), isFalse);
    expect(library.focusSession(first), isFalse);
    expect(library.finish(first), isFalse);
    expect(library.session('s'), same(next));
    expect(library.markRunning(next), isTrue);
    expect(next.phase, LibrarySessionPhase.running);
    library.finish(next);
    expect(library.section, servers);
    expect(library[servers].selection, {'offline'});
  });

  test('closing a source survives reopen and retry, not just a tab switch', () {
    library.show(worlds);
    final game = library.startSession('a');
    library.fail(game, 'crash');
    library.show(instances);
    final other = library.startSession('b');
    library.closeLibrary(worlds);
    library.show(worlds);
    library[worlds].query = 'reopened';
    library.focusSession(game);
    library.finish(library.retry(game)!);
    expect(library.focused, isNull);
    expect(library.section, isNull);
    expect(library[worlds].query, 'reopened');
    library.focusSession(other);
    library.finish(other);
    expect(library.section, instances);
  });

  test('home launches and dismissed crashes with no source return home', () {
    final home = library.startSession('home', focus: false);
    expect(library.focused, isNull);
    library.show(instances);
    final game = library.startSession('game');
    library.markRunning(game);
    library.closeLibrary();
    library.fail(game, 'crash');
    library.show(servers);
    library.focusSession(game);
    expect(library.dismissFailure(game), isTrue);
    expect(library.section, isNull);
    library.show(worlds);
    library.focusSession(home);
    library.finish(home);
    expect(library.section, isNull);
    expect(library.sessions, isEmpty);
  });

  test('duplicate IDs cannot evict a tab or consume a pending retry', () {
    final first = library.startSession('a');
    library.fail(first, 'crash');
    final other = library.startSession('b');
    expect(() => library.startSession('b'), throwsStateError);
    expect(() => library.retry(first, newId: 'b'), throwsStateError);
    expect(library.focused, same(other));
    expect(library.session('a'), same(first));
    library.finish(other);
    final next = library.retry(first, newId: 'b')!;
    expect(library.finish(other), isFalse);
    expect(library.session('b'), same(next));
  });
}
