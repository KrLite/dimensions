import 'dart:io';
import 'dart:ui' as ui;

import 'package:dimensions/identity.dart';
import 'package:dimensions/strings.dart';
import 'package:file_selector/file_selector.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  test('Every icon accepted by the core is selectable in both languages and bundled', () async {
    final ids = File('assets/instance_icons.txt').readAsLinesSync();
    final assets = (await AssetManifest.loadFromAssetBundle(rootBundle))
        .listAssets()
        .toSet();
    for (final locale in AppLocale.values) {
      final names = locale.translations.instances;
      final catalog = [
        ...names.blockNames.keys,
        ...names.itemNames.keys,
        ...names.animalNames.keys,
      ];
      expect(catalog, unorderedEquals(ids));
      for (final key in catalog) {
        expect(assets, contains('assets/icons/$key.png'));
      }
    }
  });

  test('Non-square uploads keep their aspect ratio and transparency after downscaling', () async {
    final recorder = ui.PictureRecorder();
    ui.Canvas(recorder).drawColor(const ui.Color(0x8000ff00), ui.BlendMode.src);
    final picture = recorder.endRecording();
    final source = await picture.toImage(512, 128);
    final data = await source.toByteData(format: ui.ImageByteFormat.png);
    source.dispose();
    picture.dispose();
    final encoded = await prepareInstanceIcon(
      XFile.fromData(Uint8List.sublistView(data!)),
    );
    final codec = await ui.instantiateImageCodec(encoded);
    final image = (await codec.getNextFrame()).image;
    expect((image.width, image.height), (256, 64));
    expect((await image.toByteData())!.getUint8(3), 128);
    image.dispose();
    codec.dispose();
  });

  test('Invalid images never become a persisted icon', () async {
    await expectLater(
      prepareInstanceIcon(XFile.fromData(Uint8List(12))),
      throwsA(isA<Exception>()),
    );
    await expectLater(
      prepareInstanceIcon(XFile.fromData(Uint8List(16 * 1024 * 1024 + 1))),
      throwsFormatException,
    );
  });
}
