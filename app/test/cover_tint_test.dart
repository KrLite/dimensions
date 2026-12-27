import 'dart:async';
import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:dimensions/cover_tint.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const _red = Color(0xffff0000);
const _blue = Color(0xff0000ff);
const _green = Color(0xff00ff00);
const _clear = Color(0x00000000);

Future<void> _writeCover(File file, Color sky, Color ground) async {
  final recorder = ui.PictureRecorder();
  Canvas(recorder)
    ..drawRect(const Rect.fromLTWH(0, 0, 512, 64), Paint()..color = sky)
    ..drawRect(const Rect.fromLTWH(0, 64, 512, 64), Paint()..color = ground);
  final picture = recorder.endRecording();
  final image = await picture.toImage(512, 128);
  picture.dispose();
  final png = await image.toByteData(format: ui.ImageByteFormat.png);
  image.dispose();
  await file.writeAsBytes(Uint8List.sublistView(png!));
}

LinearGradient _gradient(WidgetTester tester) {
  final box = tester.widget<DecoratedBox>(find.byType(DecoratedBox));
  return (box.decoration as BoxDecoration).gradient! as LinearGradient;
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  group('cover sampling', () {
    late File file;
    late FileImage image;

    setUp(() async {
      final dir = await Directory.systemTemp.createTemp('dimensions-cover-');
      file = File('${dir.path}/cover');
      image = FileImage(file);
      addTearDown(() async {
        await image.evict();
        await dir.delete(recursive: true);
      });
    });

    test(
      'scrubbing reuses a frame until the editor replaces the same path',
      () async {
        await _writeCover(file, _red, _blue);
        final first = coverPalette(image);
        expect(coverPalette(FileImage(File(file.path))), same(first));
        final colors = (await first)!;
        expect(colors.sky.r, greaterThan(colors.sky.b));
        expect(colors.ground.b, greaterThan(colors.ground.r));
        expect(coverPalette(image), same(first));

        await _writeCover(file, _blue, _red);
        await image.evict();
        final replacement = (await coverPalette(image))!;
        expect(replacement.sky.b, greaterThan(replacement.sky.r));
        expect(replacement.ground.r, greaterThan(replacement.ground.b));
      },
    );

    test('transparent regions borrow visible color; empty or broken art has no tint', () async {
      await _writeCover(file, _clear, _green);
      final colors = (await coverPalette(image))!;
      expect(colors.sky, colors.ground);
      expect(colors.sky.g, greaterThan(colors.sky.r));

      await image.evict();
      await _writeCover(file, _clear, _clear);
      expect(await coverPalette(image), isNull);
      await image.evict();
      await file.writeAsString('not an image');
      expect(await coverPalette(image), isNull);
    });

    testWidgets(
      'bright scenery preserves white text contrast in both layouts',
      (tester) async {
        final colors = await tester.runAsync(() async {
          await _writeCover(file, _green, _green);
          return coverPalette(image);
        });
        expect(colors, isNotNull);
        final palette = Future.value(colors);
        for (final raised in [false, true]) {
          await tester.pumpWidget(
            CoverTint(
              palette: palette,
              raised: raised,
              child: const SizedBox.expand(),
            ),
          );
          await tester.pumpAndSettle();
          final gradient = _gradient(tester);
          final shade = gradient.colors[2];
          expect(gradient.stops![2], lessThanOrEqualTo(raised ? .33 : .55));
          final background = Color.alphaBlend(shade, const Color(0xffffffff));
          final text = Color.alphaBlend(const Color(0xe6ffffff), background);
          final contrast =
              (text.computeLuminance() + .05) /
              (background.computeLuminance() + .05);
          expect(contrast, greaterThanOrEqualTo(4.5));
        }
      },
    );
  });

  testWidgets('a late preview cannot recolor its successor or the panorama', (
    tester,
  ) async {
    final old = Completer<CoverPalette?>();
    final current = Completer<CoverPalette?>();
    Future<void> show(Future<CoverPalette?>? palette) => tester.pumpWidget(
      CoverTint(palette: palette, child: const SizedBox.expand()),
    );

    await show(null);
    final standard = _gradient(tester);
    await show(old.future);
    await show(current.future);
    current.complete((sky: _blue, ground: _green));
    await tester.pumpAndSettle();
    final active = _gradient(tester);
    expect(active.colors.first.b, greaterThan(active.colors.first.r));
    expect(active.colors.last.g, greaterThan(active.colors.last.b));
    old.complete((sky: _red, ground: _red));
    await tester.pumpAndSettle();
    expect(_gradient(tester), active);

    final pending = Completer<CoverPalette?>();
    await show(pending.future);
    expect(_gradient(tester), standard);
    await show(null);
    pending.complete((sky: _red, ground: _red));
    await tester.pumpAndSettle();
    expect(_gradient(tester), standard);
  });
}
