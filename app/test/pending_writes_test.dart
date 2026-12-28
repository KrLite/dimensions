import 'dart:async';

import 'package:dimensions/pending_writes.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test(
    'one failed write does not unblock exit while another is pending',
    () async {
      final writes = PendingWrites();
      final saved = Completer<void>();
      final persisting = writes.run(() => saved.future);
      await expectLater(
        writes.run<void>(() async => throw StateError('failed')),
        throwsStateError,
      );
      expect(writes.busy, isTrue);
      saved.complete();
      await persisting;
      expect(writes.busy, isFalse);
    },
  );
}
