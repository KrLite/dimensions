import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

import '../tool/preview.dart' show PreviewBridge;

void main() {
  test(
    'hot reload never mixes a live dispatcher with regenerated call IDs',
    () {
      final root = Directory.systemTemp.createTempSync('preview-watch-');
      addTearDown(() => root.deleteSync(recursive: true));
      final bindings = Directory('${root.path}/rust')..createSync();
      final dispatch = File('${bindings.path}/frb_generated.dart')
        ..writeAsStringSync('id: 42');
      final preview = PreviewBridge(bindings);
      File('${root.path}/main.dart').writeAsStringSync('new title');
      expect(preview.canReload, isTrue);
      dispatch.writeAsStringSync('id: 43');
      expect(preview.canReload, isFalse);
      final rebuilt = PreviewBridge(bindings);
      expect(rebuilt.canReload, isTrue);
      dispatch.deleteSync();
      expect(rebuilt.canReload, isFalse);
    },
  );
}
