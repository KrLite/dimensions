import 'package:dimensions/continue_target.dart';
import 'package:dimensions/src/rust/api.dart';
import 'package:flutter_test/flutter_test.dart';

Instance row(String id, {int played = 0}) => Instance(
  id: id,
  name: id,
  version: '26.4.1',
  loader: 'Vanilla',
  loaderVersion: null,
  archived: false,
  pinned: false,
  memoryMb: 2048,
  lastPlayed: played,
);

void main() {
  test('an explicit home selection is never replaced by continue history', () {
    final a = row('a', played: 2);
    final b = row('b', played: 1);
    const target = ContinueTarget(instanceId: 'a');

    expect(homeInstance([a, b], [a, b], 'b', target), same(b));
    expect(homeInstance([a, b], [a, b], null, target), same(a));
    expect(homeInstance([a, b], [a, b], 'removed', target), same(a));
  });

  test('no continue history preserves recent and empty-library fallbacks', () {
    final recent = row('recent', played: 1);
    final other = row('other');
    expect(homeInstance([other, recent], [recent], null, null), same(recent));
    expect(homeInstance([other], const [], null, null), same(other));
    expect(homeInstance(const [], const [], null, null), isNull);
  });

  test('display names fall back only when backend names are absent', () {
    const world = ContinueTarget(
      instanceId: 'a',
      worldId: 'physical-id',
      worldName: 'Valley',
    );
    const server = ContinueTarget(
      instanceId: 'a',
      serverId: 'server-id',
      serverName: 'Friends',
      address: 'play.example.test',
    );
    expect(world.worldLabel, 'Valley');
    expect(server.serverLabel, 'Friends');
    expect(
      const ContinueTarget(
        instanceId: 'a',
        serverId: 'server-id',
        address: 'play.example.test',
      ).serverLabel,
      'play.example.test',
    );
  });

  test('continue never pretends a different account is selected', () {
    const target = ContinueTarget(instanceId: 'a', accountId: 'alex');
    expect(target.requiresAccountSelection(null), isTrue);
    expect(target.requiresAccountSelection('steve'), isTrue);
    expect(target.requiresAccountSelection('alex'), isFalse);
    expect(
      const ContinueTarget(instanceId: 'a').requiresAccountSelection('steve'),
      isFalse,
    );
  });
}
