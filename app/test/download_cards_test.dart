import 'dart:async';

import 'package:dimensions/download_cards.dart';
import 'package:dimensions/download_manager.dart';
import 'package:dimensions/src/rust/api.dart';
import 'package:dimensions/strings.dart' as i18n;
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:prism_ui/prism_ui.dart';

class _Installed extends Fake implements Instance {}

PackInstall _pack(String name) => PackInstall(
  path: '$name.mrpack',
  digest: 'digest',
  name: name,
  group: '',
  icon: '',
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
    cancelInstall: () async {},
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
              builder: (_, _) =>
                  ListView(children: [PackDownloads(manager: manager)]),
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
        done: 2,
        total: 4,
        file: 'mods/example.jar',
        fileDone: 512,
        fileTotal: 2048,
      ),
    );
    await tester.pump();
    expect(find.text(t.transfers.overallProgress), findsOneWidget);
    expect(find.text('50%'), findsOneWidget);
    expect(
      find.text(t.modpacks.installProgress(done: 2, total: 4)),
      findsOneWidget,
    );
    expect(find.text('mods/example.jar'), findsOneWidget);
    expect(find.text('512 B / 2.0 KiB'), findsOneWidget);
    expect(_bars(tester), [0.5, 0.25]);

    await tester.tap(find.text(t.common.cancel).last);
    await tester.pump();
    expect(find.text(t.transfers.cancelled), findsOneWidget);
    expect(find.text('50%'), findsOneWidget);
    await tester.tap(find.text(t.common.remove));
    await tester.pump();
    expect(find.text('Second'), findsNothing);
    await tester.tap(find.text(t.common.cancel));
    await tester.pump();
    expect(find.text(t.common.cancelling), findsOneWidget);
    expect(find.byType(TextButton), findsNothing);
    await queue.finish(tester);
    expect(find.text(t.transfers.overallProgress), findsNothing);
    await tester.tap(find.text(t.common.retry));
    await tester.pump();
    expect(find.text(t.transfers.preparing), findsOneWidget);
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
      PackEvent(done: 0, total: 0, file: file, fileDone: 32, fileTotal: 0),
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
      queue.events.addError(error);
      await queue.finish(tester);
      expect(find.text(t.transfers.failed), findsOneWidget);
      expect(find.text(error), findsOneWidget);
      expect(find.text(t.transfers.overallProgress), findsNothing);
      await tester.tap(find.text(action));
      await tester.pump();
      expect(find.text(error), findsNothing);
    }
    expect(find.text('Pack'), findsNothing);
  });

  testWidgets('completed packs can only be removed', (tester) async {
    final queue = _Queue();
    queue.manager.enqueue(_pack('Pack'));
    await queue.show(tester);
    queue.events.add(
      PackEvent(
        done: 1,
        total: 1,
        fileDone: 0,
        fileTotal: 0,
        instance: _Installed(),
      ),
    );
    await queue.finish(tester);
    expect(find.text(t.transfers.completed), findsOneWidget);
    expect(find.text(t.transfers.overallProgress), findsNothing);
    expect(find.text(t.common.cancel), findsNothing);
    expect(find.text(t.common.retry), findsNothing);
    await tester.tap(find.text(t.common.remove));
    await tester.pump();
    expect(find.text('Pack'), findsNothing);
  });
}
