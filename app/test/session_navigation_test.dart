import 'dart:async';
import 'dart:convert';

import 'package:dimensions/session_navigation.dart';
import 'package:dimensions/src/rust/api.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

Instance row(
  String id, {
  String loader = 'Fabric',
  String version = '1.21.11',
  String loaderVersion = '0.20.1',
}) => Instance(
  id: id,
  name: id,
  version: version,
  loader: loader,
  loaderVersion: loaderVersion,
  archived: false,
  pinned: false,
  memoryMb: 2048,
  lastPlayed: 0,
);

void main() {
  final messenger =
      TestWidgetsFlutterBinding.ensureInitialized().defaultBinaryMessenger;
  const channel = SessionNavigation.channel;
  const running = Progress(
    stage: Stage.running,
    pid: 19,
    attempt: 'registered',
    verified: 0,
    total: 0,
    speed: 0,
    remaining: 0,
  );
  late SessionNavigation navigation;
  final returns = <(String, String, int)>[];
  final ended = <Object?>[];
  var accepted = true;
  var prepared = 0;
  Future<void> request(String key, int pid) async {
    final done = Completer<void>();
    await messenger.handlePlatformMessage(
      channel.name,
      channel.codec.encodeMethodCall(
        MethodCall('navigationReturn', {'attempt': key, 'pid': pid}),
      ),
      (_) => done.complete(),
    );
    await done.future;
  }

  setUp(() {
    prepared = 0;
    accepted = true;
    returns.clear();
    ended.clear();
    navigation = SessionNavigation({
      'a',
    }, (id, attempt, pid) => returns.add((id, attempt, pid)))..listen();
    messenger.setMockMethodCallHandler(channel, (call) async {
      switch (call.method) {
        case 'prepareNavigation':
          return {'attempt': 'key${++prepared}', 'port': 8000, 'nonce': 'test'};
        case 'bindNavigation':
          return accepted;
        case 'endNavigation':
          ended.add(call.arguments);
          return null;
        default:
          throw MissingPluginException();
      }
    });
  });
  tearDown(() {
    navigation.dispose();
    messenger.setMockMethodCallHandler(channel, null);
  });

  test(
    'unselected branch and unsupported loaders launch without a listener',
    () async {
      for (final candidate in [
        row('b'),
        row('a', loader: 'Vanilla'),
        row('a', version: '26.4.1'),
        row('a', loaderVersion: '0.19.0'),
      ]) {
        final stream = navigation.launchFor(candidate, (ticket) {
          expect(ticket, isNull);
          return Stream.value(running);
        });
        expect(await stream.single, running);
      }
      expect(prepared, 0);
    },
  );

  test(
    'only the current listener and bound JVM may return to the workspace',
    () async {
      for (var i = 1; i <= 2; i++) {
        final events = navigation.launchFor(row('a'), (ticket) {
          expect(jsonDecode(ticket!)['attempt'], 'key$i');
          return Stream.value(running);
        });
        await for (final _ in events) {
          await request('key${i - 1}', 19);
          await request('key$i', 20);
          await request('key$i', 19);
        }
        await request('key$i', 19);
      }
      expect(returns, [('a', 'registered', 19), ('a', 'registered', 19)]);
      expect(ended, ['key1', 'key2']);
    },
  );

  test('launch failure and denied parent release listeners without losing a running process', () async {
    await expectLater(
      navigation.launchFor(row('a'), (_) => Stream.error('cancelled')),
      emitsError('cancelled'),
    );
    accepted = false;
    await for (final event in navigation.launchFor(
      row('a'),
      (_) => Stream.value(running),
    )) {
      expect(event, running);
      await request('key2', 19);
    }
    expect(returns, isEmpty);
    expect(ended, ['key1', 'key2']);
  });
}
