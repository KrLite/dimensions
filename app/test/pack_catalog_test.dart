import 'dart:async';

import 'package:dimensions/pack_catalog.dart';
import 'package:dimensions/pack_filter_menu.dart';
import 'package:dimensions/src/rust/api.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('channel changes reuse results but category changes do not', () {
    final tags = PackFilterSelection()..categories.add('rpg');
    final next = tags.copy()..releaseTypes.add('alpha');
    expect(tags.sameQuery(next), isTrue);
    next.categories.add('adventure');
    expect(tags.sameQuery(next), isFalse);
  });

  test(
    'overlapping requests share work; failed reads never poison retry',
    () async {
      final cache = CatalogCache<int>(const Duration(minutes: 1));
      const key = (false, 'same-id');
      final first = Completer<int>();
      final a = cache.get(key, () => first.future);
      final b = cache.get(key, () async => 2);
      expect(identical(a, b), isTrue);
      first.completeError('Offline');
      await expectLater(a, throwsA('Offline'));
      expect(await cache.get(key, () async => 3), 3);
      expect(await cache.get((true, 'same-id'), () async => 4), 4);
      expect(await cache.get(key, () async => 5), 3);
    },
  );

  test('cancel before identity targets only that archive operation', () async {
    const cancelled = OperationFailure(
      category: 'cancelled',
      stage: 'archive',
      message: 'Operation cancelled',
    );
    final firstEvents = StreamController<PackEvent>();
    final secondEvents = StreamController<PackEvent>();
    final cancellations = <String>[];
    Future<bool> cancel(bool preview, String id) async {
      expect(preview, isFalse);
      cancellations.add(id);
      return true;
    }

    final first = ArchiveTransfer(
      firstEvents.stream,
      preview: false,
      cancel: cancel,
    );
    first.cancel();
    final second = ArchiveTransfer(
      secondEvents.stream,
      preview: false,
      cancel: cancel,
    );
    final firstResult = expectLater(
      first.result,
      throwsA('Operation cancelled'),
    );
    firstEvents.add(
      const PackEvent(
        operationId: 'old',
        fileDone: 0,
        fileTotal: 0,
        done: 0,
        total: 0,
      ),
    );
    firstEvents.add(
      const PackEvent(
        operationId: 'old',
        failure: cancelled,
        fileDone: 0,
        fileTotal: 0,
        done: 0,
        total: 0,
      ),
    );
    secondEvents.add(
      const PackEvent(
        operationId: 'new',
        published: true,
        archive: '/packs/new.mrpack',
        fileDone: 0,
        fileTotal: 0,
        done: 0,
        total: 0,
      ),
    );
    await firstEvents.close();
    await secondEvents.close();

    await firstResult;
    expect(await second.result, '/packs/new.mrpack');
    expect(cancellations, ['old']);
  });

  test(
    'publication wins cancellation requested before the first event',
    () async {
      final events = StreamController<PackEvent>();
      final cancellations = <String>[];
      final transfer = ArchiveTransfer(
        events.stream,
        preview: true,
        cancel: (preview, id) async {
          cancellations.add(id);
          return true;
        },
      );
      transfer.cancel();
      events.add(
        const PackEvent(
          operationId: 'published',
          published: true,
          archive: '/packs/published.mrpack',
          fileDone: 0,
          fileTotal: 0,
          done: 0,
          total: 0,
        ),
      );
      await events.close();
      expect(await transfer.result, '/packs/published.mrpack');
      expect(cancellations, isEmpty);
    },
  );

  test('failure before identity never sends a stale cancellation', () async {
    final events = StreamController<PackEvent>();
    final calls = <String>[];
    final transfer = ArchiveTransfer(
      events.stream,
      preview: true,
      cancel: (_, id) async {
        calls.add(id);
        return true;
      },
    );
    transfer.cancel();
    final result = expectLater(transfer.result, throwsA('Offline'));
    events.add(
      const PackEvent(
        operationId: 'ended',
        failure: OperationFailure(
          category: 'offline',
          stage: 'archive',
          message: 'Offline',
        ),
        fileDone: 0,
        fileTotal: 0,
        done: 0,
        total: 0,
      ),
    );
    await events.close();
    await result;
    transfer.cancel();
    expect(calls, isEmpty);
  });
  test('expired and evicted results reload', () async {
    final cache = CatalogCache<int>(const Duration(minutes: 1), capacity: 1);
    await cache.get('a', () async => 1);
    await cache.get('b', () async => 2);
    expect(await cache.get('a', () async => 3), 3);
    final expired = CatalogCache<int>(Duration.zero);
    await expired.get('a', () async => 4);
    expect(await expired.get('a', () async => 5), 5);
  });
}
