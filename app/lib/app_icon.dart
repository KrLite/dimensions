import 'dart:io';
import 'dart:typed_data' show Endian;
import 'dart:ui' as ui;

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import 'accent.dart';
import 'src/rust/api.dart';
import 'strings.dart';

final _icons = File(Platform.resolvedExecutable).parent.uri
    .resolve(Platform.isMacOS ? '../Resources/icons/' : 'data/icons/');

class AppIconPreview extends StatelessWidget {
  const AppIconPreview({required this.block, required this.seed, super.key});
  final String block;
  final Color seed;

  @override
  Widget build(BuildContext context) {
    Widget layer(String name, {Color? tint}) => Image.file(
      File.fromUri(_icons.resolve('$name.png')),
      cacheWidth: 128,
      excludeFromSemantics: true,
      color: tint,
      colorBlendMode: BlendMode.srcIn,
    );
    return Stack(
      fit: StackFit.expand,
      children: [
        layer('$block-base'),
        layer('mark', tint: seed),
      ],
    );
  }
}

Future<Uint8List> renderIcon(
  File background,
  File mark,
  Color seed, {
  bool windows = false,
}) async {
  Future<ui.Image> decode(File file) async {
    final codec = await ui.instantiateImageCodec(await file.readAsBytes());
    try {
      return (await codec.getNextFrame()).image;
    } finally {
      codec.dispose();
    }
  }

  final base = await decode(background);
  ui.Image? logo;
  try {
    logo = await decode(mark);
    final recorder = ui.PictureRecorder();
    final canvas = Canvas(recorder);
    canvas.drawImage(base, Offset.zero, Paint());
    canvas.drawImage(
      logo,
      Offset.zero,
      Paint()..colorFilter = ColorFilter.mode(seed, BlendMode.srcIn),
    );
    final picture = recorder.endRecording();
    final image = await picture.toImage(base.width, base.height);
    picture.dispose();
    try {
      final png = (await image.toByteData(format: ui.ImageByteFormat.png))!
          .buffer
          .asUint8List();
      if (!windows) return png;
      // Windows LoadImage accepts a PNG-compressed 256px ICO entry.
      final ico = Uint8List(22 + png.length);
      ByteData.sublistView(ico)
        ..setUint16(2, 1, Endian.little)
        ..setUint16(4, 1, Endian.little)
        ..setUint16(10, 1, Endian.little)
        ..setUint16(12, 32, Endian.little)
        ..setUint32(14, png.length, Endian.little)
        ..setUint32(18, 22, Endian.little);
      ico.setAll(22, png);
      return ico;
    } finally {
      image.dispose();
    }
  } finally {
    base.dispose();
    logo?.dispose();
  }
}

class AppIconController {
  static const _channel = MethodChannel('dev.krlite.dimensions/icon');
  (String, Color)? _requested = Platform.isLinux
      ? null
      : ('obsidian', dimensionsPurple);
  int _revision = 0;
  void dispose() {
    _revision++;
  }

  Future<void> update(AppSettings config, Brightness system) async {
    final block =
        config.appearance == 'system' &&
            config.useDarkAppIcon &&
            system == Brightness.dark
        ? config.darkAppIcon
        : config.appIcon;
    final seed = accentAt(
      Accent.values.byName(config.accent).hue ?? config.customHue,
    );
    if (_requested == (block, seed)) return;
    _requested = (block, seed);
    final revision = ++_revision;
    final ext = Platform.isWindows ? 'ico' : 'png';
    final original = File.fromUri(_icons.resolve('$block.$ext'));
    Directory? temp;
    Future<bool> apply(File file) async =>
        revision != _revision ||
        await _channel.invokeMethod<bool>('set', file.path) == true;
    try {
      if (seed != dimensionsPurple) {
        final base = File.fromUri(_icons.resolve('$block-base.png'));
        final mark = File.fromUri(_icons.resolve('mark.png'));
        if (await base.exists() && await mark.exists()) {
          final bytes = await renderIcon(
            base,
            mark,
            seed,
            windows: Platform.isWindows,
          );
          if (revision != _revision) return;
          temp = await Directory.systemTemp.createTemp('dimensions-icon-');
          final file = await File('${temp.path}/icon.$ext').writeAsBytes(bytes);
          if (await apply(file)) return;
        }
      }
      if (!await apply(original)) throw t.preferences.iconChangeFailed;
    } on MissingPluginException {
      // The host has no runtime icon API; retain the installed launcher icon.
    } on Object {
      if (revision == _revision) {
        _requested = null;
        rethrow;
      }
    } finally {
      await temp?.delete(recursive: true);
    }
  }
}
