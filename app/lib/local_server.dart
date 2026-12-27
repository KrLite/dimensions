import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

const _timeout = Duration(seconds: 1);
const _maxCharacters = 32767;
// A status string uses at most three UTF-8 bytes per UTF-16 code unit.
const _maxFrame = 1 + 3 + 3 * _maxCharacters;

Future<bool> localServerReady(int port) async {
  if (port < 1 || port > 65535) return false;

  final elapsed = Stopwatch()..start();
  Socket? socket;
  try {
    socket = await Socket.connect(
      InternetAddress.loopbackIPv4,
      port,
      timeout: _timeout,
    );
    return await _status(socket, port).timeout(_timeout - elapsed.elapsed);
  } on IOException {
    return false;
  } on TimeoutException {
    return false;
  } on FormatException {
    return false;
  } finally {
    socket?.destroy();
  }
}

Future<bool> _status(Socket socket, int port) async {
  const host = 'localhost';
  socket.add([
    10 + host.length, 0,
    0xff, 0xff, 0xff, 0xff, 0x0f, // Protocol -1 for a version-independent ping.
    host.length, ...host.codeUnits,
    port >> 8, port & 0xff,
    1, // Enter status, not login.
    1, 0, // Status request.
  ]);
  await socket.flush();

  final length = _Length();
  Uint8List? frame;
  var filled = 0;
  await for (final chunk in socket) {
    var offset = 0;
    while (frame == null && offset < chunk.length) {
      if (!length.add(chunk[offset++])) continue;
      if (length.value < 3 || length.value > _maxFrame) return false;
      if (chunk.length - offset == length.value) {
        return _validStatus(Uint8List.sublistView(chunk, offset));
      }
      frame = Uint8List(length.value);
    }
    if (frame == null) continue;
    final end = filled + chunk.length - offset;
    if (end > frame.length) return false;
    frame.setRange(filled, end, chunk, offset);
    filled = end;
    if (filled == frame.length) return _validStatus(frame);
  }
  return false;
}

bool _validStatus(Uint8List frame) {
  if (frame[0] != 0) return false;
  final length = _Length();
  for (var i = 1; i < frame.length; i++) {
    if (!length.add(frame[i])) continue;
    if (length.value != frame.length - i - 1) return false;
    final text = utf8.decode(Uint8List.sublistView(frame, i + 1));
    if (text.length > _maxCharacters) return false;
    final status = jsonDecode(text);
    if (status case {
      'version': {'name': String name, 'protocol': int protocol},
      'description': String() || Map(isNotEmpty: true) || [_, ...],
    }) {
      if (name.isEmpty || protocol != protocol.toSigned(32)) return false;
      // Java servers can hide the player list.
      if (!status.containsKey('players')) return true;
      if (status['players'] case {'online': int(), 'max': int()}) return true;
    }
    return false;
  }
  return false;
}

// Both lengths are non-negative VarInts that fit in three bytes.
class _Length {
  int value = 0;
  int _shift = 0;

  bool add(int byte) {
    value |= (byte & 0x7f) << _shift;
    if (byte < 0x80) {
      if (_shift != 0 && byte == 0) throw const FormatException();
      return true;
    }
    _shift += 7;
    if (_shift == 21) throw const FormatException();
    return false;
  }
}
