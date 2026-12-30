import 'dart:async';

import 'package:dimensions/environment_recovery.dart';
import 'package:dimensions/pending_writes.dart';
import 'package:dimensions/src/rust/api.dart';
import 'package:dimensions/strings.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:prism_ui/prism_ui.dart';

import 'ply_checkpoint.dart';

EnvironmentReview _review({
  List<EnvironmentBackup> backups = const [],
  List<ConfigConflict> conflicts = const [],
  List<String> retained = const [],
}) => EnvironmentReview(
  backups: backups,
  conflicts: conflicts,
  retained: retained,
);

final _backup = EnvironmentBackup(
  backupId: 'backup-1',
  version: '1.21.1',
  loader: 'Fabric 0.16.14',
  confirmation: 'RESTORE BACKUP-1',
  fileCount: 3,
  totalBytes: BigInt.from(2048),
);

final _conflict = ConfigConflict(
  id: 'conflict-1',
  path: 'config/example.toml',
  current: '/retained/conflict-1/current',
  session: '/retained/conflict-1/session',
);

Widget _app(EnvironmentRecovery child) =>
    PrismApp(localizationsDelegates: const [PrismStrings()], home: child);

void main() {
  for (final lock in [
    'A game or installation is already active',
    'Instance is running',
    'Game storage is in use. Finish active tasks before moving it.',
  ]) {
    testWidgets('shows a localized busy state and retries: $lock', (
      tester,
    ) async {
      var loads = 0;
      final retry = Completer<EnvironmentReview>();
      await tester.pumpWidget(
        _app(
          EnvironmentRecovery(
            preview: true,
            id: 'instance-1',
            writable: false,
            onChanged: ([String? selected]) async => fail('Unexpected write'),
            loadReview: ({required bool preview, required String id}) async {
              if (++loads == 1) throw lock;
              return retry.future;
            },
          ),
        ),
      );
      await tester.pumpAndSettle();

      expect(find.text(lock), findsNothing);
      expect(find.text(t.library.recoveryBusy), findsOneWidget);
      expect(find.text(t.library.recoveryRetryHint), findsOneWidget);
      expect(find.text(t.common.close), findsOneWidget);
      expect(find.text(t.common.details), findsNothing);
      await tester.tap(find.text(t.common.retry));
      await tester.pump();
      expect(find.text(t.common.retry), findsNothing);
      expect(find.text(t.library.recoveryBusy), findsNothing);
      expect(find.byType(ActivityIndicator), findsOneWidget);

      retry.complete(_review(backups: [_backup]));
      await tester.pumpAndSettle();
      expect(loads, 2);
      expect(find.text(t.library.environmentBackups), findsOneWidget);
      final restore = find.widgetWithText(TextButton, t.common.restore);
      expect(tester.widget<TextButton>(restore).onPressed, isNull);
    });
  }

  testWidgets('retry after a busy conflict reloads without replaying it', (
    tester,
  ) async {
    var writes = 0;
    await tester.pumpWidget(
      _app(
        EnvironmentRecovery(
          preview: false,
          id: 'instance-1',
          writable: true,
          onChanged: ([String? selected]) async => fail('No change was made'),
          loadReview: ({required bool preview, required String id}) async =>
              writes == 0 ? _review(conflicts: [_conflict]) : _review(),
          resolveConflict:
              ({
                required bool preview,
                required String id,
                required String conflictId,
                required bool acceptSession,
              }) async {
                writes++;
                throw 'A game or installation is already active';
              },
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text(t.library.useGameFile));
    await tester.tap(find.text(t.library.useGameFile));
    await tester.pumpAndSettle();
    expect(pendingWrites.busy, isFalse);
    expect(find.text(t.library.recoveryBusy), findsOneWidget);
    await plyCheckpoint('recovery busy');
    expect(find.text(t.library.useGameFile), findsNothing);

    await tester.tap(find.text(t.common.retry));
    await tester.pumpAndSettle();
    expect(writes, 1);
    expect(find.text(t.library.noRecoveryData), findsOneWidget);
  });

  testWidgets('keeps technical errors behind the details disclosure', (
    tester,
  ) async {
    const detail = 'Permission denied: /private/instance/runtime.lock';
    await tester.pumpWidget(
      _app(
        EnvironmentRecovery(
          preview: false,
          id: 'instance-1',
          writable: true,
          onChanged: ([String? selected]) async => fail('Unexpected write'),
          loadReview: ({required bool preview, required String id}) async =>
              throw detail,
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text(t.library.recoveryFailed), findsOneWidget);
    expect(find.text(t.library.recoveryBusy), findsNothing);
    expect(find.text(detail), findsNothing);
    await tester.tap(find.text(t.common.details));
    await tester.pumpAndSettle();
    expect(find.text(detail), findsOneWidget);
    await tester.tap(find.text(t.common.details));
    await tester.pumpAndSettle();
    expect(find.text(detail), findsNothing);
  });

  testWidgets('shows both conflict sides and resolves inside write barrier', (
    tester,
  ) async {
    var loads = 0;
    var resolved = false;
    bool? accepted;
    final finish = Completer<void>();
    final changes = <String?>[];

    await tester.pumpWidget(
      _app(
        EnvironmentRecovery(
          preview: true,
          id: 'instance-1',
          writable: true,
          onChanged: ([String? selected]) async => changes.add(selected),
          loadReview: ({required bool preview, required String id}) async {
            loads++;
            return resolved
                ? _review()
                : _review(
                    conflicts: [_conflict],
                    retained: const ['crash-reports', 'mods/changed.jar'],
                  );
          },
          resolveConflict:
              ({
                required bool preview,
                required String id,
                required String conflictId,
                required bool acceptSession,
              }) async {
                accepted = acceptSession;
                await finish.future;
                resolved = true;
              },
          restoreBackup: ({
            required bool preview,
            required String id,
            required String backupId,
            required String confirmation,
            required String name,
          }) => throw UnimplementedError(),
          openRetained: ({required bool preview, required String id}) async {},
        ),
      ),
    );
    await tester.pumpAndSettle();

    expect(loads, 1);
    expect(find.text(_conflict.path), findsOneWidget);
    expect(find.textContaining(_conflict.current!), findsOneWidget);
    expect(find.textContaining(_conflict.session), findsOneWidget);
    expect(find.textContaining('mods/changed.jar'), findsOneWidget);

    await tester.tap(find.text(t.library.keepCurrent));
    await tester.pump();
    expect(pendingWrites.busy, isTrue);
    expect(accepted, isFalse);
    finish.complete();
    await tester.pumpAndSettle();

    expect(pendingWrites.busy, isFalse);
    expect(loads, 2);
    expect(changes, [null]);
    expect(find.text(t.library.noRecoveryData), findsOneWidget);
  });

  testWidgets('restores only after naming a copy and exact confirmation', (
    tester,
  ) async {
    (String, String, String)? restored;
    String? selected;
    await tester.pumpWidget(
      _app(
        EnvironmentRecovery(
          preview: false,
          id: 'instance-1',
          writable: true,
          onChanged: ([String? value]) async => selected = value,
          loadReview: ({required bool preview, required String id}) async =>
              _review(backups: [_backup]),
          resolveConflict: ({
            required bool preview,
            required String id,
            required String conflictId,
            required bool acceptSession,
          }) async {},
          restoreBackup:
              ({
                required bool preview,
                required String id,
                required String backupId,
                required String confirmation,
                required String name,
              }) async {
                restored = (backupId, confirmation, name);
                return Instance(
                  id: 'restored-copy',
                  name: name,
                  version: '1.21.1',
                  loader: 'Fabric',
                  loaderVersion: '0.16.14',
                  archived: false,
                  pinned: false,
                  memoryMb: 4096,
                  lastPlayed: 0,
                );
              },
          openRetained: ({required bool preview, required String id}) async {},
        ),
      ),
    );
    await tester.pumpAndSettle();

    await tester.tap(find.text(t.common.restore));
    await tester.pumpAndSettle();
    expect(find.text(t.library.restoreEnvironmentWarning), findsOneWidget);
    final fields = find.byType(EditableText);
    expect(fields, findsNWidgets(2));
    await tester.enterText(fields.at(0), 'Recovered pack');
    await tester.enterText(fields.at(1), 'wrong');
    await tester.pump();
    expect(
      tester
          .widget<TextButton>(
            find.widgetWithText(TextButton, t.common.restore).last,
          )
          .onPressed,
      isNull,
    );

    await tester.enterText(fields.at(1), _backup.confirmation);
    await tester.pump();
    await tester.tap(find.widgetWithText(TextButton, t.common.restore).last);
    await tester.pumpAndSettle();

    expect(restored, (
      _backup.backupId,
      _backup.confirmation,
      'Recovered pack',
    ));
    expect(selected, 'restored-copy');
    expect(pendingWrites.busy, isFalse);
  });
}
