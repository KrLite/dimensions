import 'dart:async';

import 'package:dimensions/file_dialogs.dart';
import 'package:flutter/animation.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  final macOS = TargetPlatformVariant.only(TargetPlatform.macOS);

  testWidgets('lets a menu finish closing before opening the panel', (
    tester,
  ) async {
    final menu = AnimationController(
      vsync: tester,
      duration: const Duration(milliseconds: 200),
      value: 1,
    )..reverse();
    addTearDown(menu.dispose);
    double? atLaunch;
    final result = runFileDialog(() async {
      atLaunch = menu.value;
      return 'folder';
    });
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    expect(atLaunch, isNull);
    // AnimationController retires its ticker on the first frame past duration.
    await tester.pump(const Duration(milliseconds: 116));
    expect(atLaunch, 0);
    expect(await result, 'folder');
  }, variant: macOS);

  testWidgets('a repeating ticker or stalled frames cannot hold the panel', (
    tester,
  ) async {
    final ticker = tester.createTicker((_) {})..start();
    var launches = 0;
    final result = runFileDialog(() async => ++launches);
    await tester.pump();
    expect(launches, 0);
    await tester.binding.delayed(const Duration(milliseconds: 300));
    expect(launches, 1);
    expect(await result, 1);
    ticker.dispose();
    await tester.pump();
    expect(launches, 1);
  }, variant: macOS);

  testWidgets('blocks overlapping panels and resets after cancel and error', (
    tester,
  ) async {
    final panel = Completer<String?>();
    var opened = false;
    final first = runFileDialog(() {
      opened = true;
      return panel.future;
    });
    expect(await runFileDialog(() async => 1), isNull);
    expect(opened, isFalse);
    await tester.pump();
    expect(opened, isTrue);
    expect(await runFileDialog(() async => 2), isNull);
    panel.complete(null);
    expect(await first, isNull);

    final error = StateError('panel failed');
    final failed = expectLater(
      runFileDialog<String>(() async => throw error),
      throwsA(same(error)),
    );
    await tester.pump();
    await failed;
    final retry = runFileDialog(() async => 'file');
    await tester.pump();
    expect(await retry, 'file');
  }, variant: macOS);

  testWidgets('other platforms open immediately and independently', (
    tester,
  ) async {
    final panel = Completer<String?>();
    expect(runFileDialog(() => panel.future), same(panel.future));
    expect(await runFileDialog(() async => 'file'), 'file');
    panel.complete(null);
  }, variant: TargetPlatformVariant.only(TargetPlatform.windows));
}
