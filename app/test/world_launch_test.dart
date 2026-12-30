import 'package:dimensions/src/rust/api.dart';
import 'package:dimensions/strings.dart' show t;
import 'package:dimensions/world_launch.dart';
import 'package:flutter_test/flutter_test.dart';

Instance row(String id) => Instance(
  id: id,
  name: 'Instance $id',
  version: '26.4.1',
  loader: 'Vanilla',
  loaderVersion: null,
  archived: false,
  pinned: false,
  memoryMb: 2048,
  lastPlayed: 0,
);

WorldTarget target({
  required bool copy,
  required bool direct,
  String world = 'original',
  bool? menuOnly,
}) => WorldTarget(
  instanceId: 'owner',
  worldId: world,
  folder: 'Valley',
  direct: direct,
  requiresCopy: copy,
  trial: copy ? 'fresh-evidence' : null,
  menuOnly: menuOnly,
);

void main() {
  test(
    'same-instance trial requires confirmation and passes fresh evidence',
    () async {
      var confirmations = 0;
      var copies = 0;
      final launch = await resolveWorldLaunch(
        preview: true,
        id: 'original',
        name: 'Valley',
        instanceId: 'owner',
        targetRow: row,
        resolve: (_, _) async => target(copy: true, direct: false),
        confirm: (_, _, _) async {
          confirmations++;
          return true;
        },
        copy: (id, instance, evidence) async {
          copies++;
          expect(
            (id, instance, evidence),
            ('original', 'owner', 'fresh-evidence'),
          );
          return target(copy: false, direct: true, world: 'copy');
        },
      );

      expect(confirmations, 1);
      expect(copies, 1);
      expect(launch?.target.worldId, 'copy');
      expect(launch?.row.id, 'owner');
      expect(launch?.title, 'Valley');
    },
  );

  test('declining a trial publishes nothing', () async {
    var copied = false;
    final launch = await resolveWorldLaunch(
      preview: true,
      id: 'original',
      name: 'Valley',
      targetRow: row,
      resolve: (_, _) async => target(copy: true, direct: false),
      confirm: (_, _, _) async => false,
      copy: (_, _, _) async {
        copied = true;
        return target(copy: false, direct: true);
      },
    );
    expect(launch, isNull);
    expect(copied, isFalse);
  });

  test(
    'menu-only evidence, not direct capability, controls the dialog',
    () async {
      var confirmed = false;
      final launch = await resolveWorldLaunch(
        preview: true,
        id: 'safe',
        name: 'Old Valley',
        targetRow: row,
        resolve: (_, _) async =>
            target(copy: false, direct: false, menuOnly: false),
        confirm: (_, _, _) async {
          confirmed = true;
          return true;
        },
      );
      expect(launch?.title, 'Old Valley');
      expect(confirmed, isFalse);
    },
  );

  test(
    'a copied old world explains menu selection in the same dialog',
    () async {
      String? message;
      final launch = await resolveWorldLaunch(
        preview: true,
        id: 'old',
        name: 'Old Valley',
        targetRow: row,
        resolve: (_, _) async =>
            target(copy: true, direct: false, menuOnly: true),
        confirm: (_, body, _) async {
          message = body;
          return true;
        },
        copy: (_, _, _) async =>
            target(copy: false, direct: false, world: 'copy', menuOnly: true),
      );
      expect(message, contains(t.resources.chooseWorldInGame));
      expect(launch?.title, isNot('Old Valley'));
    },
  );

  test('admitted direct world needs neither dialog nor copy', () async {
    var confirmed = false;
    var copied = false;
    final launch = await resolveWorldLaunch(
      preview: true,
      id: 'safe',
      name: 'Valley',
      targetRow: row,
      resolve: (_, _) async => target(copy: false, direct: true),
      confirm: (_, _, _) async {
        confirmed = true;
        return true;
      },
      copy: (_, _, _) async {
        copied = true;
        return target(copy: false, direct: true);
      },
    );
    expect(launch, isNotNull);
    expect(confirmed, isFalse);
    expect(copied, isFalse);
  });
}
