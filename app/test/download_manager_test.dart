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

const _init = PackEvent(done: 0, total: 0, fileDone: 0, fileTotal: 0);
const _progress = PackEvent(
  done: 2,
  total: 5,
  file: 'mods/map.jar',
  fileDone: 128,
  fileTotal: 1024,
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
const _published = PackEvent(
  done: 5,
  total: 5,
  fileDone: 0,
  fileTotal: 0,
  instance: _instance,
);

class _Native {
  final starts = <(bool, InstallRequest)>[];
  final mods = <Completer<void>>[];
  final streams = <StreamController<PackEvent>>[];
  final signals = <Completer<void>>[];

  Stream<PackEvent> install(bool preview, PackInstall request) {
    starts.add((preview, request));
    final stream = StreamController<PackEvent>();
    streams.add(stream);
    return stream.stream;
  }

  Future<void> cancel() {
    final signal = Completer<void>();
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
      mod: (preview, request) {
        native.starts.add((preview, request));
        final pending = Completer<void>();
        native.mods.add(pending);
        return pending.future;
      },
      onFailure: failures.add,
      install: native.install,
      cancelInstall: native.cancel,
    );
    addTearDown(manager.dispose);
  });

  test(
    'publication holds the write and FIFO slot until stream close',
    () async {
      final jobs = manager.jobs;
      final first = manager.enqueue(_pack('Map'));
      final second = manager.enqueue(_pack('Next'));
      final stream = native.streams.single;
      expect(jobs, [first, second]);
      expect(jobs.clear, throwsUnsupportedError);
      expect(first.stage, DownloadStage.running);
      expect(second.stage, DownloadStage.queued);
      expect(manager.busy, isTrue);
      expect(pendingWrites.busy, isTrue);
      manager.remove(first);
      manager.remove(second);
      expect(jobs, [first, second]);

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
      stream.add(_progress);
      await pumpEventQueue(times: 1);
      expect(updates.last, (2, 5, 'mods/map.jar', 128, 1024));
      stream.add(_published);
      await pumpEventQueue(times: 1);
      await manager.cancel(first);
      expect(native.signals, isEmpty);
      expect(native.starts, [(true, first.request)]);
      expect(first.stage, DownloadStage.running);
      expect(installed, isEmpty);
      expect(pendingWrites.busy, isTrue);

      await stream.close();
      await pumpEventQueue(times: 1);
      expect(installed, [_instance]);
      expect(first.instance, _instance);
      expect(first.stage, DownloadStage.completed);
      expect(second.stage, DownloadStage.running);
      expect(native.starts.last, (true, second.request));
      manager.remove(first);
      expect(jobs, [second]);
      await native.streams.last.close();
      await pumpEventQueue(times: 1);
      expect(manager.busy, isFalse);
      expect(pendingWrites.busy, isFalse);
    },
  );

  test(
    'early cancellation waits for init and gates the next install',
    () async {
      final first = manager.enqueue(_pack('Map'));
      final skipped = manager.enqueue(_pack('Skip'));
      final next = manager.enqueue(_pack('Next'));
      final stream = native.streams.single;
      await manager.cancel(skipped);
      expect(skipped.stage, DownloadStage.cancelled);
      final cancel = manager.cancel(first);
      final duplicate = manager.cancel(first);
      expect(first.stage, DownloadStage.cancelling);
      expect(native.signals, isEmpty);
      stream.add(_init);
      stream.add(_progress);
      await pumpEventQueue(times: 1);
      final ack = native.signals.single;
      await stream.close();
      await pumpEventQueue(times: 1);
      expect(next.stage, DownloadStage.queued);
      expect(pendingWrites.busy, isTrue);
      ack.complete();
      await Future.wait([cancel, duplicate]);
      await pumpEventQueue(times: 1);
      expect(first.stage, DownloadStage.cancelled);
      expect(native.starts, [(true, first.request), (true, next.request)]);
      await manager.cancel(first);
      await manager.cancel(skipped);
      expect(native.signals, hasLength(1));
      expect(failures, isEmpty);
      await native.streams.last.close();
      await pumpEventQueue(times: 1);
    },
  );

  test(
    'a pre-init failure never signals cancellation into the next job',
    () async {
      final first = manager.enqueue(_pack('Map'));
      final next = manager.enqueue(_pack('Next'));
      final cancel = manager.cancel(first);
      final stream = native.streams.single;
      stream.addError('lock unavailable');
      await pumpEventQueue(times: 1);
      expect(failures, isEmpty);
      expect(next.stage, DownloadStage.queued);
      await stream.close();
      await cancel;
      await pumpEventQueue(times: 1);
      expect(first.stage, DownloadStage.failed);
      expect(first.error, 'lock unavailable');
      expect(failures, [first]);
      expect(native.signals, isEmpty);
      expect(next.stage, DownloadStage.running);
      await native.streams.last.close();
      await pumpEventQueue(times: 1);
    },
  );

  test('publication wins over a late cancellation error', () async {
    final job = manager.enqueue(_pack('Map'));
    final stream = native.streams.single;
    stream.add(_init);
    await pumpEventQueue(times: 1);
    final cancel = manager.cancel(job);
    stream.add(_published);
    await stream.close();
    await pumpEventQueue(times: 1);
    expect(manager.busy, isTrue);
    native.signals.single.completeError('too late');
    await cancel;
    await pumpEventQueue(times: 1);
    expect(job.stage, DownloadStage.completed);
    expect(job.error, isNull);
    expect(installed, [_instance]);
    expect(failures, isEmpty);
    expect(manager.busy, isFalse);
  });

  test('cancel rejection leaves the active install cancellable', () async {
    final job = manager.enqueue(_pack('Map'));
    final stream = native.streams.single;
    stream.add(_init);
    await pumpEventQueue(times: 1);
    final cancel = manager.cancel(job);
    native.signals.single.completeError('not accepted');
    await cancel;
    expect(job.stage, DownloadStage.running);
    expect(job.error, 'not accepted');
    expect(failures, isEmpty);
    final again = manager.cancel(job);
    native.signals.last.complete();
    await again;
    expect(job.stage, DownloadStage.cancelling);
    expect(pendingWrites.busy, isTrue);
    await stream.close();
    await pumpEventQueue(times: 1);
    expect(job.stage, DownloadStage.cancelled);
    expect(job.error, isNull);
  });

  test(
    'install failure survives cancel and retries the reviewed snapshot',
    () async {
      final selected = ['map'];
      final request = _pack('Map', selected);
      selected.clear();
      expect(request.selected.clear, throwsUnsupportedError);
      final job = manager.enqueue(request);
      final next = manager.enqueue(_pack('Next'));
      final stream = native.streams.single;
      stream.add(_progress);
      await pumpEventQueue(times: 1);
      final cancel = manager.cancel(job);
      stream.addError('bad digest');
      await stream.close();
      native.signals.single.complete();
      await cancel;
      await pumpEventQueue(times: 1);
      expect(job.stage, DownloadStage.failed);
      expect(job.error, 'bad digest');
      expect(failures, [job]);
      final retry = manager.retry(job)!;
      expect(manager.retry(job), isNull);
      expect(failures.single, job);
      expect(manager.jobs, [next, retry]);
      expect(retry.stage, DownloadStage.queued);
      expect(retry.error, isNull);
      expect(retry.done, 0);
      expect(retry.file, isNull);
      native.streams.last.add(_published);
      await native.streams.last.close();
      await pumpEventQueue(times: 1);
      expect(native.starts.last, (true, request));
      expect((retry.request as PackInstall).selected, ['map']);
      native.streams.last.add(_published);
      await native.streams.last.close();
      await pumpEventQueue(times: 1);
      expect(installed, [_instance, _instance]);
      expect(failures, [job]);
    },
  );

  test('confirmed mods and repairs share the queue without using pack cancellation', () async {
    const request = ModInstall(
      target: 'instance',
      name: 'Map',
      project: 'map',
      digest: 'plan',
      repair: 'report',
    );
    final job = manager.enqueue(request);
    final next = manager.enqueue(_pack('Pack'));
    await manager.cancel(job);
    expect(native.signals, isEmpty);
    expect(next.stage, DownloadStage.queued);
    native.mods.single.completeError('verification failed');
    await pumpEventQueue();
    expect(failures, [job]);
    final retry = manager.retry(job)!;
    expect(identical(retry.request, request), isTrue);
    native.streams.single.add(_published);
    await native.streams.single.close();
    await pumpEventQueue();
    expect(changed, isEmpty);
    native.mods.last.complete();
    await pumpEventQueue();
    expect(changed, ['instance']);
    expect(manager.busy, isFalse);
  });

  test(
    'a silent disconnect without a cancellation is a retryable failure',
    () async {
      final job = manager.enqueue(_pack('Map'));
      native.streams.single.add(_progress);
      await native.streams.single.close();
      await pumpEventQueue();
      expect(job.stage, DownloadStage.failed);
      expect(failures, [job]);
      expect(job.error, isNotEmpty);
      expect(installed, isEmpty);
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
    expect(manager.busy, isTrue);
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
