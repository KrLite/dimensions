import 'dart:io';

import 'package:dimensions/pack_media.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('deduplicates bridge calls and keeps preview root identity', () async {
    final temp = await Directory.systemTemp.createTemp('dimensions-pack-media');
    addTearDown(() => temp.delete(recursive: true));
    final image = File('${temp.path}/image.media');
    await image.writeAsString('<svg xmlns="http://www.w3.org/2000/svg"></svg>');
    final requests = <(bool, String, String)>[];
    final media = PackMedia(
      preview: true,
      fetch: ({required preview, required url, required kind}) async {
        requests.add((preview, url, kind));
        return image.path;
      },
    );

    final files = await Future.wait([
      media.file('https://cdn.example/image.svg?revision=2', 'image'),
      media.file('https://cdn.example/image.svg?revision=2', 'image'),
    ]);
    expect(files.first?.path, image.path);
    expect(files.last?.path, image.path);
    expect(requests, [
      (true, 'https://cdn.example/image.svg?revision=2', 'image'),
    ]);
    final picture = await media.picture(
      'https://cdn.example/image.svg?revision=2',
    );
    expect(picture?.svg, isTrue);
    expect(requests, [
      (true, 'https://cdn.example/image.svg?revision=2', 'image'),
    ]);
  });

  test('bridge failures and non-files remain presentation fallbacks', () async {
    final failed = PackMedia(
      preview: false,
      fetch: ({required preview, required url, required kind}) async {
        throw StateError('private query must not reach the widget');
      },
    );
    expect(
      await failed.file('https://cdn.example/image.png?token=private', 'image'),
      isNull,
    );

    final missing = PackMedia(
      preview: false,
      fetch: ({required preview, required url, required kind}) async =>
          '/missing/media.file',
    );
    expect(await missing.file('https://cdn.example/missing', 'icon'), isNull);
  });
}
