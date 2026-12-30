import 'dart:async';

import 'package:dimensions/download_manager.dart';
import 'package:dimensions/pending_writes.dart';
import 'package:dimensions/src/rust/api.dart';
import 'package:flutter_test/flutter_test.dart';

PackInstall _pack(String name, [Iterable<String> selected = const []]) =>
    PackInstall(
      path: '/packs/$name.mrpack',
      digest: 'digest-$name',
      name: name,
      group: 'Local',
      icon: 'stone',
      selected: selected,
    );

const _mod = ModInstall(
  target: 'instance',
  name: 'Map mod',
  project: 'map',
  digest: 'plan',
  repair: 'report',
);

const _instance = Instance(
  id: 'map',
  name: 'Map',
  version: '1.21',
  loader: 'Fabric',
  archived: false,
  pinned: false,
  memoryMb: 2048,
  lastPlayed: 0,
);

PackEvent _event(
  String operationId, {
  int done = 0,
  int total = 0,
  String? file,
  int fileDone = 0,
  int fileTotal = 0,
  OperationFailure? failure,
  Instance? instance,
  String? archive,
  bool? published,
}) => PackEvent(
  operationId: operationId,
  done: done,
  total: total,
  file: file,
  fileDone: fileDone,
  fileTotal: fileTotal,
  failure: failure,
  instance: instance,
  archive: archive,
  published: published,
);

OperationFailure _failure(
  String category,
  String message, {
  String stage = 'install',
  String? file,
}) => OperationFailure(
  category: category,
  stage: stage,
  file: file,
  message: message,
);

class _Native {
  final starts = <(bool, InstallRequest)>[];
  final streams = <StreamController<PackEvent>>[];
  final cancels = <(bool, String)>[];
  final signals = <Completer<bool>>[];

  Stream<PackEvent> install(bool preview, PackInstall request) =>
      _start(preview, request);

  Stream<PackEvent> mod(bool preview, ModInstall request) =>
      _start(preview, request);

  Stream<PackEvent> _start(bool preview, InstallRequest request) {
    starts.add((preview, request));
    final stream = StreamController<PackEvent>();
    streams.add(stream);
    return stream.stream;
  }

  Future<bool> cancel({required bool preview, required String operationId}) {
    cancels.add((preview, operationId));
    final signal = Completer<bool>();
    signals.add(signal);
    return signal.future;
  }
}

void main() {
  late _Native native;
  late DownloadManager manager;
  late List<Instance> installed;
  late List<String> changed;
  late List<DownloadJob> failures;

  setUp(() {
    native = _Native();
    installed = [];
    changed = [];
    failures = [];
    manager = DownloadManager(
      preview: true,
      onInstalled: installed.add,
      onModInstalled: changed.add,
      mod: native.mod,
      onFailure: failures.add,
      install: native.install,
      cancelInstall: native.cancel,
    );
    addTearDown(manager.dispose);
  });

  test(
    'publication holds the FIFO and write slot until stream close',
    () async {
      final jobs = manager.jobs;
      final first = manager.enqueue(_pack('Map'));
      final second = manager.enqueue(_pack('Next'));
      final stream = native.streams.single;
      expect(jobs, [first, second]);
      expect(jobs.clear, throwsUnsupportedError);
      expect(first.stage, DownloadStage.running);
      expect(second.stage, DownloadStage.queued);
      expect(pendingWrites.busy, isTrue);

      final updates = <(int, int, String?, int, int)>[];
      manager.addListener(() {
        updates.add((
          first.done,
          first.total,
          first.file,
          first.fileDone,
          first.fileTotal,
        ));
      });
      stream.add(
        _event(
          'pack-1',
          done: 2,
          total: 5,
          file: 'mods/map.jar',
          fileDone: 128,
          fileTotal: 1024,
        ),
      );
      await pumpEventQueue(times: 1);
      expect(updates.last, (2, 5, 'mods/map.jar', 128, 1024));
      stream.add(
        _event(
          'pack-1',
          done: 5,
          total: 5,
          instance: _instance,
          published: true,
        ),
      );
      await pumpEventQueue(times: 1);
      await manager.cancel(first);
      expect(native.cancels, isEmpty);
      expect(first.stage, DownloadStage.running);
      expect(installed, isEmpty);
      expect(second.stage, DownloadStage.queued);
      expect(pendingWrites.busy, isTrue);

      await stream.close();
      await pumpEventQueue(times: 1);
      expect(installed, [_instance]);
      expect(first.stage, DownloadStage.completed);
      expect(second.stage, DownloadStage.running);
      expect(native.starts.last, (true, second.request));
      native.streams.last.add(
        _event('pack-2', instance: _instance, published: true),
      );
      await native.streams.last.close();
      await pumpEventQueue(times: 1);
      expect(manager.busy, isFalse);
      expect(pendingWrites.busy, isFalse);
    },
  );

  test(
    'cancel before the first event sends once after the operation ID',
    () async {
      final first = manager.enqueue(_pack('Map'));
      final skipped = manager.enqueue(_pack('Skip'));
      final next = manager.enqueue(_pack('Next'));
      await manager.cancel(skipped);
      expect(skipped.stage, DownloadStage.cancelled);

      final cancel = manager.cancel(first);
      final duplicate = manager.cancel(first);
      expect(first.stage, DownloadStage.cancelling);
      expect(native.cancels, isEmpty);
      final stream = native.streams.single;
      stream.add(_event('pack-1'));
      await pumpEventQueue(times: 1);
      expect(native.cancels, [(true, 'pack-1')]);
      stream.add(
        _event('pack-1', failure: _failure('cancelled', 'Import cancelled')),
      );
      await stream.close();
      await pumpEventQueue(times: 1);
      expect(next.stage, DownloadStage.queued);
      expect(pendingWrites.busy, isTrue);

      native.signals.single.complete(true);
      await Future.wait([cancel, duplicate]);
      await pumpEventQueue(times: 1);
      expect(first.stage, DownloadStage.cancelled);
      expect(first.error, isNull);
      expect(next.stage, DownloadStage.running);
      expect(native.cancels, hasLength(1));
      native.streams.last.add(
        _event('pack-2', instance: _instance, published: true),
      );
      await native.streams.last.close();
      await pumpEventQueue(times: 1);
    },
  );

  test('terminal event before a pending cancel never sends it', () async {
    final first = manager.enqueue(_pack('Map'));
    final next = manager.enqueue(_pack('Next'));
    final cancel = manager.cancel(first);
    final stream = native.streams.single;
    stream.add(
      _event(
        'pack-1',
        failure: _failure(
          'verification',
          'Checksum mismatch',
          stage: 'verify',
          file: 'mods/map.jar',
        ),
      ),
    );
    await stream.close();
    await cancel;
    await pumpEventQueue(times: 1);
    expect(native.cancels, isEmpty);
    expect(first.stage, DownloadStage.failed);
    expect(first.error, 'Checksum mismatch');
    expect(first.failure?.stage, 'verify');
    expect(first.failure?.file, 'mods/map.jar');
    expect(failures, [first]);
    expect(next.stage, DownloadStage.running);
    await native.streams.last.close();
    await pumpEventQueue(times: 1);
  });

  test(
    'stream close before an ID releases a pending cancel without sending',
    () async {
      final job = manager.enqueue(_pack('Map'));
      final cancel = manager.cancel(job);
      await native.streams.single.close();
      await cancel;
      await pumpEventQueue(times: 1);
      expect(native.cancels, isEmpty);
      expect(job.stage, DownloadStage.failed);
      expect(job.error, isNotEmpty);
      expect(failures, [job]);
    },
  );

  test('publication wins over a late cancellation error', () async {
    final job = manager.enqueue(_pack('Map'));
    final stream = native.streams.single;
    stream.add(_event('pack-1'));
    await pumpEventQueue(times: 1);
    final cancel = manager.cancel(job);
    expect(native.cancels, [(true, 'pack-1')]);
    stream.add(_event('pack-1', instance: _instance, published: true));
    await stream.close();
    await pumpEventQueue(times: 1);
    expect(pendingWrites.busy, isTrue);
    native.signals.single.completeError('too late');
    await cancel;
    await pumpEventQueue(times: 1);
    expect(job.stage, DownloadStage.completed);
    expect(job.error, isNull);
    expect(installed, [_instance]);
    expect(failures, isEmpty);
    expect(pendingWrites.busy, isFalse);
  });

  test('cancel rejection leaves the operation cancellable', () async {
    final job = manager.enqueue(_pack('Map'));
    final stream = native.streams.single;
    stream.add(_event('pack-1'));
    await pumpEventQueue(times: 1);
    final rejected = manager.cancel(job);
    native.signals.single.complete(false);
    await rejected;
    expect(job.stage, DownloadStage.running);
    expect(job.error, isNull);
    expect(job.canCancel, isTrue);

    final accepted = manager.cancel(job);
    native.signals.last.complete(true);
    await accepted;
    stream.add(
      _event('pack-1', failure: _failure('cancelled', 'Import cancelled')),
    );
    await stream.close();
    await pumpEventQueue(times: 1);
    expect(job.stage, DownloadStage.cancelled);
    expect(native.cancels, [(true, 'pack-1'), (true, 'pack-1')]);
  });

  test(
    'failure survives cancel and retry receives a new operation ID',
    () async {
      final selected = ['map'];
      final request = _pack('Map', selected);
      selected.clear();
      expect(request.selected.clear, throwsUnsupportedError);
      final job = manager.enqueue(request);
      final stream = native.streams.single;
      stream.add(
        _event(
          'pack-old',
          done: 2,
          total: 5,
          failure: _failure('verification', 'Bad digest'),
        ),
      );
      await pumpEventQueue(times: 1);
      await stream.close();
      await pumpEventQueue(times: 1);
      expect(job.stage, DownloadStage.failed);
      expect(job.operationId, 'pack-old');
      expect(failures, [job]);

      final retry = manager.retry(job)!;
      expect(manager.retry(job), isNull);
      expect(retry.request, same(request));
      native.streams.last.add(_event('pack-new'));
      await pumpEventQueue(times: 1);
      expect(retry.operationId, 'pack-new');
      expect(retry.operationId, isNot(job.operationId));
      native.streams.last.add(
        _event('pack-new', instance: _instance, published: true),
      );
      await native.streams.last.close();
      await pumpEventQueue(times: 1);
      expect(retry.stage, DownloadStage.completed);
      expect((retry.request as PackInstall).selected, ['map']);
      expect(installed, [_instance]);
      expect(native.cancels, isEmpty);
    },
  );

  test(
    'mods use operation cancellation and publish only after close and ack',
    () async {
      final job = manager.enqueue(_mod);
      final next = manager.enqueue(_pack('Pack'));
      expect(job.canCancel, isTrue);
      final cancel = manager.cancel(job);
      native.streams.single.add(_event('mod-1'));
      await pumpEventQueue(times: 1);
      expect(native.cancels, [(true, 'mod-1')]);
      native.streams.single.add(
        _event('mod-1', failure: _failure('cancelled', 'Install cancelled')),
      );
      await native.streams.single.close();
      await pumpEventQueue(times: 1);
      expect(next.stage, DownloadStage.queued);
      native.signals.single.complete(true);
      await cancel;
      await pumpEventQueue(times: 1);
      expect(job.stage, DownloadStage.cancelled);
      expect(next.stage, DownloadStage.running);

      native.streams.last.add(
        _event('pack-1', instance: _instance, published: true),
      );
      await native.streams.last.close();
      await pumpEventQueue(times: 1);
      final retry = manager.retry(job)!;
      native.streams.last.add(
        _event('mod-2', archive: '/cache/map.jar', published: true),
      );
      expect(changed, isEmpty);
      await native.streams.last.close();
      await pumpEventQueue(times: 1);
      expect(retry.stage, DownloadStage.completed);
      expect(retry.operationId, 'mod-2');
      expect(retry.archive, '/cache/map.jar');
      expect(changed, ['instance']);
    },
  );

  test('history pruning never drops active or queued jobs', () async {
    final first = manager.enqueue(_pack('Map'));
    final next = manager.enqueue(_pack('Next'));
    for (var i = 0; i < 25; i++) {
      await manager.cancel(manager.enqueue(_pack('Skipped $i')));
    }
    expect(manager.jobs, hasLength(22));
    expect(manager.jobs.take(2), [first, next]);
    await native.streams.single.close();
    await pumpEventQueue(times: 1);
    expect(next.stage, DownloadStage.running);
    await native.streams.last.close();
    await pumpEventQueue(times: 1);
    expect(manager.jobs, hasLength(20));
    expect(manager.jobs.take(2), [first, next]);
    expect(manager.busy, isFalse);
  });
}
