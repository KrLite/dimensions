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

  test(
    'failed and cancelled writes release their own slots for retries',
    () async {
      final writes = PendingWrites();

      await expectLater(
        writes.run<void>(() async => throw StateError('failed')),
        throwsStateError,
      );
      expect(writes.busy, isFalse);

      expect(await writes.run(() async => false), isFalse);
      expect(writes.busy, isFalse);

      final retry = Completer<void>();
      final saving = writes.run(() => retry.future);
      expect(writes.busy, isTrue);
      retry.complete();
      await saving;
      expect(writes.busy, isFalse);
    },
  );

  test('a cancelled file selection never occupies a write slot', () async {
    final writes = PendingWrites();
    final selection = Completer<String?>();
    var mutations = 0;

    Future<void> importSelectedFile() async {
      final path = await selection.future;
      if (path == null) return;
      await writes.run(() async => mutations++);
    }

    final importing = importSelectedFile();
    expect(writes.busy, isFalse);
    selection.complete(null);
    await importing;
    expect(writes.busy, isFalse);
    expect(mutations, 0);
  });

  test('overlapping close attempts share one visible busy prompt', () async {
    final writes = PendingWrites();
    final exit = PendingWriteExitBarrier(writes);
    final saving = Completer<void>();
    final prompt = Completer<void>();
    final operation = writes.run(() => saving.future);
    var prompts = 0;

    Future<void> showPrompt() {
      prompts++;
      return prompt.future;
    }

    final first = exit.canExit(showPrompt);
    final second = exit.canExit(showPrompt);
    expect(prompts, 1);
    prompt.complete();
    expect(await first, isFalse);
    expect(await second, isFalse);

    saving.complete();
    await operation;
    expect(await exit.canExit(showPrompt), isTrue);
    expect(prompts, 1);
  });

  test(
    'a failed busy prompt can be retried without hiding active writes',
    () async {
      final writes = PendingWrites();
      final exit = PendingWriteExitBarrier(writes);
      final saving = Completer<void>();
      final operation = writes.run(() => saving.future);
      var prompts = 0;

      await expectLater(
        exit.canExit(() async {
          prompts++;
          throw StateError('prompt failed');
        }),
        throwsStateError,
      );
      expect(writes.busy, isTrue);
      expect(
        await exit.canExit(() async {
          prompts++;
        }),
        isFalse,
      );
      expect(prompts, 2);

      saving.complete();
      await operation;
    },
  );

  test('exit is released only after the last overlapping write', () async {
    final writes = PendingWrites();
    final exit = PendingWriteExitBarrier(writes);
    final first = Completer<void>();
    final second = Completer<void>();
    final firstWrite = writes.run(() => first.future);
    final secondWrite = writes.run(() => second.future);

    first.complete();
    await firstWrite;
    expect(await exit.canExit(() async {}), isFalse);

    second.complete();
    await secondWrite;
    expect(await exit.canExit(() async => fail('must not show')), isTrue);
  });
}
