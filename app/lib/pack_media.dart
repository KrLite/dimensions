import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'src/rust/api.dart' as api;

typedef PackMediaFetch = Future<String> Function({
  required bool preview,
  required String url,
  required String kind,
});
typedef PackPicture = ({File file, bool svg});

class PackMedia {
  PackMedia({required this.preview, this._fetch = api.fetchMedia});

  final bool preview;
  final PackMediaFetch _fetch;
  final _files = <(String, String), Future<File?>>{};

  Future<File?> file(String url, String kind) {
    final key = (kind, url);
    final existing = _files[key];
    if (existing != null) return existing;
    final pending = _load(url, kind);
    _files[key] = pending;
    unawaited(
      pending.then((file) {
        if (file == null && identical(_files[key], pending)) _files.remove(key);
      }),
    );
    return pending;
  }

  Future<File?> _load(String url, String kind) async {
    try {
      final path = await _fetch(preview: preview, url: url, kind: kind);
      final file = File(path);
      return path.isNotEmpty && file.isAbsolute && await file.exists()
          ? file
          : null;
    } on Object {
      return null;
    }
  }

  Future<PackPicture?> picture(String url) async {
    final local = await file(url, 'image');
    if (local == null) return null;
    RandomAccessFile? reader;
    try {
      reader = await local.open();
      final prefix = await reader.read(512);
      var text = utf8.decode(prefix, allowMalformed: true).trimLeft();
      if (text.startsWith('\ufeff')) text = text.substring(1).trimLeft();
      final xml = text.startsWith('<?xml')
          ? text.substring(text.indexOf('?>') + 2).trimLeft()
          : text;
      return (file: local, svg: xml.startsWith('<svg'));
    } on Object {
      return null;
    } finally {
      await reader?.close();
    }
  }
}
