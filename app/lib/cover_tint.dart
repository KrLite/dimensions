import 'dart:async';
import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/widgets.dart';

typedef CoverPalette = ({Color sky, Color ground});

// The deck and background share a decoded frame. Evicting a replaced FileImage
// gives it a new stream key, even if the path (or file size) hasn't changed.
final _palettes = Expando<Future<CoverPalette?>>();

Future<CoverPalette?> coverPalette(FileImage image) {
  final stream = image.resolve(ImageConfiguration.empty);
  return _palettes[stream.key] ??= _firstFrame(stream);
}

Future<CoverPalette?> _firstFrame(ImageStream stream) {
  final result = Completer<CoverPalette?>();
  late final ImageStreamListener listener;
  listener = ImageStreamListener(
    (info, _) {
      stream.removeListener(listener);
      result.complete(_sample(info.image).whenComplete(info.dispose));
    },
    onError: (_, _) {
      stream.removeListener(listener);
      result.complete(null);
    },
    reportErrors: false,
  );
  stream.addListener(listener);
  return result.future;
}

Future<CoverPalette?> _sample(ui.Image image) async {
  // Downscale before readback, including for very tall or wide screenshots.
  const width = 32, height = 24;
  final recorder = ui.PictureRecorder();
  Canvas(recorder).drawImageRect(
    image,
    Rect.fromLTWH(0, 0, image.width.toDouble(), image.height.toDouble()),
    const Rect.fromLTWH(0, 0, width * 1.0, height * 1.0),
    Paint()..filterQuality = FilterQuality.low,
  );
  final picture = recorder.endRecording();
  final ui.Image thumbnail;
  try {
    thumbnail = await picture.toImage(width, height);
  } finally {
    picture.dispose();
  }
  try {
    final bytes = await thumbnail.toByteData(
      format: ui.ImageByteFormat.rawStraightRgba,
    );
    if (bytes == null) return null;
    final pixels = Uint8List.sublistView(bytes);
    final middle = pixels.length ~/ 2;
    final sky = _ink(pixels, 0, middle);
    final ground = _ink(pixels, middle, pixels.length);
    if (sky == null && ground == null) return null;
    return (sky: sky ?? ground!, ground: ground ?? sky!);
  } finally {
    thumbnail.dispose();
  }
}

Color? _ink(Uint8List pixels, int start, int end) {
  var red = 0, green = 0, blue = 0, weight = 0;
  for (var i = start; i < end; i += 4) {
    final r = pixels[i], g = pixels[i + 1], b = pixels[i + 2];
    // Favor scenery over neutral clouds, UI, and transparent margins.
    final high = math.max(r, math.max(g, b));
    final low = math.min(r, math.min(g, b));
    final w = pixels[i + 3] * (high - low + 16);
    red += r * w;
    green += g * w;
    blue += b * w;
    weight += w;
  }
  if (weight == 0) return null;
  // Remove the shared brightness and cap the accent so white labels stay legible.
  final low = math.min(red, math.min(green, blue));
  final high = math.max(red, math.max(green, blue));
  final scale = 48 / math.max(96 * weight, high - low);
  return Color.fromARGB(
    255,
    9 + ((red - low) * scale).round(),
    10 + ((green - low) * scale).round(),
    17 + ((blue - low) * scale).round(),
  );
}

class CoverTint extends StatelessWidget {
  const CoverTint({
    super.key,
    this.palette,
    this.raised = false,
    required this.child,
  });

  final Future<CoverPalette?>? palette;
  final bool raised;
  final Widget child;

  static const _default = LinearGradient(
    begin: Alignment.topCenter,
    end: Alignment.bottomCenter,
    colors: [
      Color(0x73040816),
      Color(0x000b091c),
      Color(0x000b091c),
      Color(0x890b091c),
      Color(0xe60b091c),
    ],
    stops: [0, .18, .34, .72, 1],
  );

  Widget _shade(CoverPalette? colors) => DecoratedBox(
    position: DecorationPosition.foreground,
    decoration: BoxDecoration(
      gradient: colors == null
          ? _default
          : LinearGradient(
              begin: Alignment.topCenter,
              end: Alignment.bottomCenter,
              colors: [
                colors.sky.withAlpha(0x83),
                colors.sky.withAlpha(0x0a),
                colors.ground.withAlpha(0xc2),
                colors.ground.withAlpha(0xf2),
              ],
              stops: raised ? const [0, .10, .32, 1] : const [0, .24, .53, 1],
            ),
    ),
    child: child,
  );

  @override
  Widget build(BuildContext context) {
    if (palette == null) return _shade(null);
    return FutureBuilder<CoverPalette?>(
      // Drop both the previous snapshot and the old Image on replacement.
      key: ObjectKey(palette),
      future: palette,
      builder: (_, snapshot) => _shade(snapshot.data),
    );
  }
}
