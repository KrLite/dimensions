import 'package:dimensions/main.dart' show LocalPackDetails;
import 'package:dimensions/src/rust/api.dart';
import 'package:dimensions/strings.dart' show t;
import 'package:flutter_test/flutter_test.dart';

void main() {
  LocalPack pack(
    String name, {
    bool folder = false,
    bool valid = true,
    bool enabled = true,
  }) => LocalPack(
    name: name,
    folder: folder,
    valid: valid,
    enabled: enabled,
    bytes: 1536,
  );

  test('folders and non-archives have no visibility switch', () {
    void toggle() => fail('Not a pack archive');
    expect(pack('folder.zip', folder: true).visibilitySwitch(toggle), isNull);
    expect(pack('notes.txt').visibilitySwitch(toggle), isNull);
  });

  test('hidden ZIP files can be enabled unless locked', () {
    final hidden = pack('sky.ZIP.disabled', enabled: false);
    var visible = false;
    final control = hidden.visibilitySwitch(() => visible = !visible)!;
    expect(control.value, isFalse);
    control.onChanged!(true);
    expect(visible, isTrue);
    expect(hidden.visibilitySwitch(null)!.onChanged, isNull);
  });

  test('broken archives can be hidden but not re-enabled', () {
    var hidden = false;
    void toggle() => hidden = !hidden;
    final broken = pack('broken.zip', valid: false);
    broken.visibilitySwitch(toggle)!.onChanged!(false);
    expect(hidden, isTrue);
    final disabled = pack('broken.zip.disabled', valid: false, enabled: false);
    expect(disabled.visibilitySwitch(toggle)!.onChanged, isNull);
  });

  test('details distinguish archive visibility and show size in KiB', () {
    final hidden = pack('sky.ZIP.disabled', enabled: false);
    expect(hidden.details, '${t.resourcePacks.hiddenFromGame}\n1.5 KiB');
    expect(
      pack('sky.zip').details,
      '${t.resourcePacks.availableInGame}\n1.5 KiB',
    );
  });
}
