import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:prism_ui/prism_ui.dart' show systemFontOf;

Future<void> testExecutable(FutureOr<void> Function() testMain) async {
  final env = Platform.environment;
  final font = env['DIMENSIONS_TEST_FONT'];
  if (font != null &&
      font.isNotEmpty &&
      !env.containsKey('PLY_FONT_MAP') &&
      env['PLY_TEST_FONTS'] != '1') {
    setUpAll(() => _loadFonts(font));
  }
  await testMain();
}

Future<ByteData> _read(String path) async =>
    ByteData.sublistView(await File(path).readAsBytes());

Future<void> _loadFonts(String path) async {
  TestWidgetsFlutterBinding.ensureInitialized();
  // Prism selects different system aliases for body and display text.
  final font = _read(path);
  final families = {
    for (final platform in TargetPlatform.values) ...{
      systemFontOf(platform).family,
      systemFontOf(platform, display: true).family,
    },
    'monospace',
    'SF Mono',
    'Consolas',
  };
  for (final family in families) {
    await (FontLoader(family)..addFont(font)).load();
  }
  final manifest =
      jsonDecode(await rootBundle.loadString('FontManifest.json')) as List;
  for (final entry in manifest) {
    final loader = FontLoader(entry['family'] as String);
    for (final font in entry['fonts'] as List) {
      loader.addFont(rootBundle.load(font['asset'] as String));
    }
    await loader.load();
  }
}
