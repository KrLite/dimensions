import 'package:dimensions/main.dart';
import 'package:dimensions/src/rust/api.dart';
import 'package:flutter_test/flutter_test.dart';

GameSession _client(String id) => GameSession(
  Instance(
    id: id,
    name: id,
    version: '26.4.1',
    loader: 'Fabric',
    loaderVersion: '0.20.1',
    archived: false,
    pinned: false,
    memoryMb: 2048,
    lastPlayed: 0,
  ),
  id,
  null,
  false,
  LaunchMode.demo,
  development: true,
);

void main() {
  const running = Progress(
    stage: Stage.running,
    verified: 0,
    total: 0,
    remaining: 0,
    speed: 0,
    pid: 41,
  );
  const error = SessionReport(
    text: 'missing\nend',
    culprit: 1,
    advice: 'Mods',
    issues: [
      DependencyIssue(
        line: 0,
        parent: 'A',
        target: 'B',
        modId: 'bb',
        constraint: '2+',
      ),
    ],
  );
  const next = SessionReport(text: 'new', culprit: -1, advice: '', issues: []);
  late GameSession a, b, c;
  late LogComparison comparison;
  late ComparedLog log;
  setUp(() {
    a = _client('a')
      ..queued = false
      ..progress = running;
    b = _client('b');
    c = _client('c')
      ..queued = false
      ..failure = 'No Java';
    comparison = LogComparison()..update([a, b, c]);
    log = comparison.logs[a]!;
  });

  test('comparison keeps selected clients and avoids pre-launch logs', () {
    expect(comparison.pair, (a, b));
    expect(comparison.logs.keys, [a]);
    expect(compareFailure(c, null), 'No Java');
    comparison.pair = (c, a);
    comparison.update([b, a, c]);
    expect(comparison.pair, (c, a));
    expect(comparison.logs[a], same(log));
    comparison.update([a, b]);
    expect(comparison.pair, (b, a));
    comparison.update([b]);
    expect(comparison.pair, isNull);
    expect(comparison.logs, isEmpty);
  });

  test('dependency issues take precedence over incidental log errors', () {
    final incidental = LogTail(
      const SessionReport(
        text: 'Caused by: MinecraftClientHttpException[status=401]',
        culprit: 0,
        advice: '',
        issues: [],
      ),
      live: true,
    );
    expect(compareFailure(a, incidental), isNull);
    expect(log.accept(error), isTrue);
    expect(log.tail!.error, 0);
    expect(compareFailure(a, log.tail), 'A → B 2+');
    log.seek(log.tail!.error);
    expect(log.accept(next), isFalse);
    expect(log.tail!.lines.first, 'missing');
    log.seek(null);
    expect(log.accept(next), isTrue);
    expect(compareFailure(a, log.tail), isNull);
    expect(log.accept(null), isTrue);
    expect(log.readFailed, isTrue);
    expect(log.tail!.lines, ['new']);
    expect(log.accept(next), isTrue);
    expect(log.readFailed, isFalse);
  });

  test('late reads cannot replace the final log or populate a retry', () {
    a.failure = 'Exited';
    comparison.update([a, b, c]);
    expect(log.accept(error), isFalse);
    final failed = comparison.logs[a]!;
    expect(failed, isNot(same(log)));
    comparison.pair = (b, c);
    comparison.update([a, b, c]);
    expect(comparison.logs[a], same(failed));
    a
      ..failure = null
      ..progress = null
      ..queued = true;
    comparison.update([a, b, c]);
    expect(failed.accept(error), isFalse);
    expect(comparison.logs, isEmpty);
    final replacement = _client('a')
      ..queued = false
      ..progress = running;
    comparison.update([replacement, b]);
    expect(comparison.logs.keys, [replacement]);
    expect(comparison.logs[replacement]!.tail, isNull);
  });
}
