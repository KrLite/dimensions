import 'dart:async';

import 'package:dimensions/pack_catalog.dart';
import 'package:dimensions/pack_filter_menu.dart';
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
