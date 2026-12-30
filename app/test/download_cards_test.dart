import 'dart:async';
import 'dart:ui' show SemanticsRole;

import 'package:dimensions/download_cards.dart';
import 'package:dimensions/download_manager.dart';
import 'package:dimensions/identity.dart';
import 'package:dimensions/src/rust/api.dart';
import 'package:dimensions/src/rust/frb_generated.dart';
import 'package:dimensions/strings.dart' as i18n;
import 'package:dimensions/tabler.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:prism_ui/icons/icons.dart';
import 'package:prism_ui/prism_ui.dart';

class _Installed extends Fake implements Instance {}

class _OfflineMedia extends Fake implements RustLibApi {
  final requests = <(bool, String, String)>[];

  @override
  Future<String> crateApiFetchMedia({
    required bool preview,
    required String url,
    required String kind,
  }) async {
    requests.add((preview, url, kind));
    throw 'Media is unavailable offline';
  }
}

PackInstall _pack(String name, {String icon = '', String? iconUrl}) =>
    PackInstall(
      path: '$name.mrpack',
      digest: 'digest',
      name: name,
      group: '',
      icon: icon,
      iconUrl: iconUrl,
      selected: const [],
    );

class _Queue {
  late StreamController<PackEvent> events;
  late final manager = DownloadManager(
    preview: false,
    onInstalled: (_) {},
    onModInstalled: (_) => fail('Unexpected mod install'),
    onFailure: (_) {},
    install: (_, _) {
      events = StreamController<PackEvent>();
      return events.stream;
    },
    cancelInstall: ({
      required bool preview,
      required String operationId,
    }) async => true,
  );

  Future<void> finish(WidgetTester tester) async {
    unawaited(events.close());
    // Drain the stream and manager futures before painting the terminal state.
    await tester.pump();
    await tester.pump();
  }

  Future<void> show(WidgetTester tester) async {
    addTearDown(manager.dispose);
    await tester.pumpWidget(
      PrismApp(
        localizationsDelegates: const [i18n.PrismStrings()],
        home: Center(
          child: SizedBox(
            width: 280,
            child: ListenableBuilder(
              listenable: manager,
              builder: (_, _) => Column(
                children: [
                  DownloadProgress(manager: manager),
                  Expanded(
                    child: ListView(
                      children: [PackDownloads(manager: manager)],
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

Iterable<double?> _bars(WidgetTester tester) => tester
    .widgetList<LinearProgressIndicator>(find.byType(LinearProgressIndicator))
    .map((bar) => bar.value);

void main() {
  final t = i18n.t;
  testWidgets('header fades without displacing the task list', (tester) async {
    final queue = _Queue();
    await queue.show(tester);
    double top() => tester.getTopLeft(find.byType(ListView)).dy;
    final initial = top();
    Future<void> middle() async {
      await tester.pump(const Duration(milliseconds: 80));
      final fade = tester.widget<FadeTransition>(
        find.descendant(
          of: find.byType(DownloadProgress),
          matching: find.byType(FadeTransition),
        ),
      );
      expect(fade.opacity.value, inExclusiveRange(0, 1));
      expect(top(), initial);
      await tester.pump(const Duration(milliseconds: 150));
    }

    queue.manager.enqueue(_pack('Test'));
    await tester.pump();
    await middle();
    await queue.finish(tester);
    await middle();
    expect(find.byTooltip(t.transfers.overallProgress), findsNothing);
    expect(top(), initial);
  });

  testWidgets('overall progress announces the displayed percent only once', (
    tester,
  ) async {
    final queue = _Queue();
    queue.manager.enqueue(_pack('Pack'));
    await queue.show(tester);
    final progress = find.bySemanticsLabel(t.transfers.overallProgress);
    expect(tester.getSemantics(progress).role, SemanticsRole.loadingSpinner);
    expect(tester.getSemantics(progress).value, isEmpty);
    for (final (done, total, percent) in [
      (2, 3, '66%'),
      (999, 1000, '99%'),
      (3, 3, '100%'),
    ]) {
      queue.events.add(
        PackEvent(done: done, total: total, fileDone: 0, fileTotal: 0),
      );
      await tester.pump();
      expect(find.text(percent), findsOneWidget);
      final node = tester.getSemantics(progress);
      expect(node.role, SemanticsRole.progressBar);
      expect(node.value, percent);
      expect(find.bySemanticsLabel(percent), findsNothing);
    }
    await queue.finish(tester);
  });

  for (final accessible in [true, false]) {
    final mode = accessible ? 'accessible navigation' : 'touch';
    testWidgets('$mode keeps the count beside usable commands', (tester) async {
      if (accessible) {
        tester.platformDispatcher.accessibilityFeaturesTestValue =
            const FakeAccessibilityFeatures(accessibleNavigation: true);
        addTearDown(
          tester.platformDispatcher.clearAccessibilityFeaturesTestValue,
        );
      }
      final queue = _Queue();
      queue.manager.enqueue(_pack('Pack'));
      await queue.show(tester);
      queue.events.add(
        const PackEvent(done: 2, total: 3, fileDone: 0, fileTotal: 0),
      );
      await tester.pump();
      final count = t.modpacks.installProgress(done: 2, total: 3);
      final before = tester.getRect(find.text(count));
      if (!accessible) {
        await tester.tap(find.text('Pack'));
        await tester.pump();
      }
      await tester.pump(const Duration(milliseconds: 300));
      expect(tester.getRect(find.text(count)), before);
      expect(tester.getSemantics(find.text(count)).label, contains(count));
      for (final label in [t.common.cancel, t.common.details]) {
        final command = find.byTooltip(label).hitTestable();
        expect(command, findsOneWidget);
        expect(tester.getRect(command).overlaps(before), isFalse);
      }
      await queue.finish(tester);
    });
  }

  testWidgets('queued packs do not dilute the current manifest progress', (
    tester,
  ) async {
    final queue = _Queue();
    queue.manager.enqueue(_pack('First'));
    queue.manager.enqueue(_pack('Second'));
    await queue.show(tester);
    expect(find.text(t.transfers.preparing), findsOneWidget);
    expect(find.text(t.transfers.queued), findsOneWidget);
    queue.events.add(
      const PackEvent(
        operationId: 'pack-1',
        done: 2,
        total: 4,
        file: 'mods/example.jar',
        fileDone: 512,
        fileTotal: 2048,
      ),
    );
    await tester.pump();
    expect(find.byTooltip(t.transfers.overallProgress), findsOneWidget);
    expect(find.text('50%'), findsOneWidget);
    expect(
      find.text(t.modpacks.installProgress(done: 2, total: 4)),
      findsOneWidget,
    );
    expect(find.text('mods/example.jar'), findsOneWidget);
    expect(find.text('512 B / 2.0 KiB'), findsOneWidget);
    expect(_bars(tester), [0.5, 0.25]);
    await tester.pumpAndSettle();

    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    addTearDown(mouse.removePointer);
    await mouse.addPointer(location: tester.getCenter(find.text('Second')));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip(t.common.cancel).last);
    await tester.pumpAndSettle();
    expect(find.text(t.transfers.cancelled), findsOneWidget);
    expect(find.text('50%'), findsOneWidget);
    await tester.tap(find.text(t.common.remove));
    await tester.pump();
    expect(find.text('Second'), findsNothing);
    await mouse.moveTo(tester.getCenter(find.text('First')));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip(t.common.cancel));
    await tester.pump();
    expect(find.text(t.common.cancelling), findsOneWidget);
    expect(find.byTooltip(t.common.cancel), findsNothing);
    queue.events.add(
      const PackEvent(
        operationId: 'pack-1',
        done: 2,
        total: 4,
        fileDone: 0,
        fileTotal: 0,
        failure: OperationFailure(
          category: 'cancelled',
          stage: 'install',
          message: 'Cancelled',
        ),
      ),
    );
    await queue.finish(tester);
    await tester.pumpAndSettle();
    expect(find.byTooltip(t.transfers.overallProgress), findsNothing);
    await tester.tap(find.text(t.common.retry));
    await tester.pump();
    expect(find.text(t.transfers.preparing), findsOneWidget);
    await queue.finish(tester);
  });

  testWidgets(
    'file length and hover do not move the queue; details track progress',
    (tester) async {
      final queue = _Queue();
      queue.manager.enqueue(_pack('Active'));
      queue.manager.enqueue(_pack('Waiting'));
      await queue.show(tester);
      Future<void> emit(String file) async {
        queue.events.add(
          PackEvent(
            done: 1,
            total: 2,
            file: file,
            fileDone: 2000,
            fileTotal: 4096,
          ),
        );
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 300));
      }

      await emit('a.jar');
      double top() => tester.getTopLeft(find.text('Waiting')).dy;
      final before = top();
      final long = 'mods/${'filename-' * 8}.jar';
      await emit(long);
      expect(top(), before);
      final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
      addTearDown(mouse.removePointer);
      await mouse.addPointer(location: tester.getCenter(find.text('Active')));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 200));
      expect(top(), before);
      final count = t.modpacks.installProgress(done: 1, total: 2);
      expect(tester.getSemantics(find.text(count)).label, contains(count));
      await tester.tap(find.byTooltip(t.common.details).first);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 500));
      Finder detail(String text) => find.descendant(
        of: find.byType(AlertDialog),
        matching: find.text(text),
      );
      expect(detail(long), findsOneWidget);
      await emit('next.jar');
      expect(detail('next.jar'), findsOneWidget);
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(find.byType(AlertDialog), findsNothing);
      await queue.manager.cancel(queue.manager.jobs.last);
      await queue.finish(tester);
    },
  );

  testWidgets('keyboard focus reveals the command without a mouse', (
    tester,
  ) async {
    final queue = _Queue();
    queue.manager.enqueue(_pack('Keyboard'));
    await queue.show(tester);
    queue.events.add(
      const PackEvent(done: 1, total: 2, fileDone: 0, fileTotal: 0),
    );
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 200));
    expect(find.byTooltip(t.common.cancel).hitTestable(), findsOneWidget);
    final count = t.modpacks.installProgress(done: 1, total: 2);
    expect(tester.getSemantics(find.text(count)).label, contains(count));
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pump();
    expect(find.text(t.common.cancelling), findsOneWidget);
    await queue.finish(tester);
  });

  testWidgets('unknown totals stay indeterminate with long names', (
    tester,
  ) async {
    final queue = _Queue();
    final name = 'Long pack name ' * 8;
    final file = '${'very-long-file-' * 8}.jar';
    queue.manager.enqueue(_pack(name));
    await queue.show(tester);
    queue.events.add(
      PackEvent(
        operationId: 'pack-1',
        done: 0,
        total: 0,
        file: file,
        fileDone: 32,
        fileTotal: 0,
      ),
    );
    await tester.pump();
    expect(find.text('32 B'), findsOneWidget);
    for (final label in [name, file]) {
      expect(
        find.byWidgetPredicate((w) => w is Tooltip && w.message == label),
        findsOneWidget,
      );
    }
    expect(_bars(tester), [null, null]);
    expect(tester.takeException(), isNull);
    await queue.finish(tester);
  });

  testWidgets('shows failure details and replaces them on retry or removal', (
    tester,
  ) async {
    const error = 'Could not verify mods/example.jar: checksum mismatch';
    final queue = _Queue();
    queue.manager.enqueue(_pack('Pack'));
    await queue.show(tester);
    for (final action in [t.common.retry, t.common.remove]) {
      queue.events.add(
        const PackEvent(
          operationId: 'pack-failure',
          done: 0,
          total: 0,
          fileDone: 0,
          fileTotal: 0,
          failure: OperationFailure(
            category: 'verification',
            stage: 'verify',
            file: 'mods/example.jar',
            message: error,
          ),
        ),
      );
      await queue.finish(tester);
      await tester.pump(const Duration(milliseconds: 300));
      expect(find.text(t.transfers.failed), findsOneWidget);
      expect(find.text(error), findsOneWidget);
      expect(find.byTooltip(t.transfers.overallProgress), findsNothing);
      await tester.tap(find.text(action));
      await tester.pump();
      expect(find.text(error), findsNothing);
    }
    expect(find.text('Pack'), findsNothing);
  });

  testWidgets('offline project icons fall back without retrying on progress', (
    tester,
  ) async {
    const packUrl = 'https://cdn.modrinth.com/data/pack/icon.png';
    const modUrl = 'https://cdn.modrinth.com/data/mod/icon.webp';
    final media = _OfflineMedia();
    RustLib.initMock(api: media);
    addTearDown(RustLib.dispose);
    final queue = _Queue();
    queue.manager.enqueue(_pack('Pack', icon: 'grass', iconUrl: packUrl));
    final mod = queue.manager.enqueue(
      const ModInstall(
        target: 'instance',
        project: 'mod',
        name: 'Map',
        digest: 'plan',
        iconUrl: modUrl,
      ),
    );
    await queue.show(tester);
    await tester.pump();
    expect(
      tester.widget<InstanceIcon>(find.byType(InstanceIcon)).icon,
      'grass',
    );
    expect(
      find.byWidgetPredicate((w) => w is GlyphIcon && w.glyph == Tabler.puzzle),
      findsOneWidget,
    );
    queue.events.add(
      const PackEvent(done: 1, total: 2, fileDone: 1, fileTotal: 2),
    );
    await tester.pump();
    await queue.manager.cancel(mod);
    await queue.finish(tester);
    expect(media.requests, [(false, packUrl, 'icon'), (false, modUrl, 'icon')]);
  });

  testWidgets(
    'completed packs retain the selected icon and can only be removed',
    (tester) async {
      final queue = _Queue();
      queue.manager.enqueue(_pack('Pack', icon: 'book'));
      await queue.show(tester);
      final icon = find.byType(InstanceIcon);
      expect(tester.widget<InstanceIcon>(icon).icon, 'book');
      expect(tester.getSize(icon), const Size.square(42));
      queue.events.add(
        PackEvent(
          operationId: 'pack-1',
          published: true,
          done: 1,
          total: 1,
          fileDone: 0,
          fileTotal: 0,
          instance: _Installed(),
        ),
      );
      await queue.finish(tester);
      await tester.pumpAndSettle();
      expect(find.text(t.transfers.completed), findsOneWidget);
      expect(tester.widget<InstanceIcon>(icon).icon, 'book');
      expect(find.byTooltip(t.transfers.overallProgress), findsNothing);
      expect(find.byTooltip(t.common.cancel), findsNothing);
      expect(find.text(t.common.retry), findsNothing);
      await tester.tap(find.text(t.common.remove));
      await tester.pump();
      expect(find.text('Pack'), findsNothing);
    },
  );
}
