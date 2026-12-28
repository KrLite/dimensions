import 'package:dimensions/main.dart' show WorldDetails;
import 'package:dimensions/src/rust/api.dart';
import 'package:dimensions/strings.dart' show t;
import 'package:flutter_test/flutter_test.dart';

void main() {
  final time = DateTime(2026, 4, 12, 15, 5).millisecondsSinceEpoch ~/ 1000;
  World world(bool backup) => World(
    name: '山谷',
    folder: 'Valley (2)',
    modified: time,
    played: time - 3600,
    backup: backup,
  );
  final save = world(false);
  final snapshot = world(true);

  test('only saves can be copied to other unarchived instances', () {
    Instance row(String id, {bool archived = false}) => Instance(
      id: id,
      name: 'Survival',
      version: '26.4.1',
      loader: 'Vanilla',
      loaderVersion: null,
      archived: archived,
      pinned: false,
      memoryMb: 2048,
      lastPlayed: 0,
    );
    final rows = [row('a'), row('b'), row('c', archived: true)];
    expect(save.destinations('a', rows), [rows[1]]);
    expect(snapshot.destinations('a', rows), isEmpty);
  });

  test('search matches display name, folder and the correct kind', () {
    expect(save.matches('山谷'), isTrue);
    expect(snapshot.matches('valley (2)'), isTrue);
    expect(snapshot.matches(snapshot.kind.toLowerCase()), isTrue);
    expect(save.matches(snapshot.kind.toLowerCase()), isFalse);
  });

  test('details use last played for saves and modified time for backups', () {
    expect(
      save.details,
      [
        save.kind,
        'Valley (2)',
        '2026-04-12 14:05',
      ].join(t.common.listSeparator),
    );
    expect(
      snapshot.details,
      [
        snapshot.kind,
        'Valley (2)',
        '2026-04-12 15:05',
      ].join(t.common.listSeparator),
    );
  });
}
