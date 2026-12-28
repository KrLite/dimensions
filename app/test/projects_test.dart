import 'dart:io';

import 'package:dimensions/main.dart' show GradleRun, GradleSession;
import 'package:dimensions/src/rust/api.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  final saved = [
    RecentProject(
      root: Directory('one').absolute.path,
      javaHome: 'jdk-21',
      tasks: const ['removed', ':server:runServer', 'build'],
    ),
  ];
  GradleSession open(String path, {List<RecentProject>? history}) {
    final session = GradleSession(
      GradleProject(
        root: path,
        name: 'demo',
        environments: const [],
        wrapper: 'wrapper-$path',
      ),
      history ?? saved,
    );
    addTearDown(session.dispose);
    return session;
  }

  GradleStatus result({
    List<String> tasks = const [],
    bool finished = true,
    bool cancelled = false,
    String output = '',
    int culprit = -1,
  }) => GradleStatus(
    finished: finished,
    success: finished && culprit == -1,
    cancelled: cancelled,
    output: output,
    tasks: tasks,
    culprit: culprit,
    advice: '',
  );

  const tasks = ['build', ':client:runClient', ':server:runServer'];
  GradleSession discover() {
    final session = open('one')..trusted = true;
    final discovery = session.job = GradleRun('');
    session.accept(discovery, result(tasks: tasks));
    return session;
  }

  test('trust and discovered tasks belong to one inspection', () {
    final session = discover();
    expect(session.canRun('build'), isTrue);
    final reopened = open('one');
    expect(reopened.javaHome, 'jdk-21');
    expect(reopened.canRun(''), isFalse);
    expect(reopened.canRun('build'), isFalse);
    reopened.trusted = true;
    expect(reopened.canRun(''), isTrue);
    expect(reopened.canRun('build'), isFalse);
    expect(reopened.visible, isEmpty);
    for (final fresh in [open('one', history: const []), open('two')]) {
      expect(fresh.javaHome, isEmpty);
      expect(fresh.recent, isEmpty);
      expect(fresh.canRun(''), isFalse);
      expect(fresh.visible, isEmpty);
      expect(fresh.job, isNull);
    }
  });

  test('history ranks discovered tasks without granting stale task names', () {
    final session = discover();
    expect(session.visible, [
      ':server:runServer',
      'build',
      ':client:runClient',
    ]);
    expect(session.canRun('removed'), isFalse);
    session.recent = const [':client:runClient'];
    final refresh = session.job = GradleRun('');
    session.accept(refresh, result(tasks: tasks));
    expect(session.visible, [
      ':client:runClient',
      'build',
      ':server:runServer',
    ]);
    session.filter(' RUNc ');
    expect(session.visible, [':client:runClient']);
    expect(session.canRun('build'), isTrue);
    expect(session.canRun('runClient'), isFalse);
  });

  test('a failed build unlocks tasks and counts interior blank lines', () {
    final session = discover();
    final build = session.job = GradleRun('build');
    session.accept(build, result(finished: false, output: 'start'));
    expect(session.busy, isTrue);
    expect(session.canRun(''), isFalse);
    expect(build.lineCount, 1);
    expect(build.log.culprit, isNull);
    session.accept(build, result(output: 'start\n\nfailure\n', culprit: 2));
    expect(build.lineCount, 3);
    expect(build.log.culprit, 2);
    expect(build.log.number(2), '3');
    expect(build.success, isFalse);
    expect(session.canRun('build'), isTrue);
  });

  test(
    'stop waits for terminal status and preserves tasks until rediscovery',
    () async {
      final session = discover()..filter(' RUNc ');
      final refresh = session.job = GradleRun('');
      final stopped = session.stop();
      expect(refresh.stopping, isTrue);
      expect(session.stop(), same(stopped));
      var acknowledged = false;
      final completion = stopped.then((_) => acknowledged = true);
      session.accept(refresh, result(finished: false));
      await Future<void>.value();
      expect(acknowledged, isFalse);
      expect(session.busy, isTrue);
      session.accept(refresh, result(cancelled: true));
      await completion;
      expect(session.busy, isFalse);
      expect(refresh.success, isFalse);
      expect(session.canRun('build'), isTrue);
      final retry = session.job = GradleRun('');
      session.accept(retry, result(tasks: ['new:runClient', 'check']));
      expect(session.visible, ['new:runClient']);
      expect(session.canRun('build'), isFalse);
    },
  );
}
