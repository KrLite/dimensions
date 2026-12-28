import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:dimensions/local_server.dart';
import 'package:flutter_test/flutter_test.dart';

List<int> _length(int n) => [for (; n >= 128; n >>= 7) (n & 127) | 128, n];

List<int> _frame(List<int> body) => [..._length(body.length), ...body];

List<int> _response(String json) {
  final bytes = utf8.encode(json);
  return _frame([0, ..._length(bytes.length), ...bytes]);
}

const _status = '{"version":{"name":"old","protocol":47},"description":"LAN"}';

Future<bool> _probe(
  Future<void> Function(Socket) reply, {
  Duration deadline = const Duration(seconds: 2),
}) async {
  final server = await ServerSocket.bind(InternetAddress.loopbackIPv4, 0);
  addTearDown(server.close);
  final port = server.port;
  final expected = [
    19,
    0,
    255,
    255,
    255,
    255,
    15,
    9,
    ...ascii.encode('localhost'),
    port >> 8,
    port & 255,
    1,
    1,
    0,
  ];
  final accepted = server.first;
  final result = localServerReady(port).timeout(deadline);
  final peer = await accepted.timeout(const Duration(seconds: 2));
  addTearDown(peer.destroy);
  final request = <int>[];
  final received = Completer<void>();
  final closed = peer.listen((bytes) {
    request.addAll(bytes);
    if (!received.isCompleted && request.length >= expected.length) {
      received.complete();
    }
  }).asFuture<void>();
  await received.future.timeout(const Duration(seconds: 2));
  await reply(peer);
  final ready = await result;
  await closed.timeout(const Duration(seconds: 1));
  expect(request, expected);
  return ready;
}

Future<bool> _send(List<int> bytes, {bool close = false}) =>
    _probe((peer) async {
      peer.add(bytes);
      await peer.flush();
      if (close) await peer.close();
    });

void main() {
  test(
    'reads a split Java status without waiting for the peer to close',
    () async {
      final response = _response(
        jsonEncode({
          'version': {'name': 'custom', 'protocol': 123456},
          'players': {'online': 2, 'max': 8},
          'description': {'text': '世界' * 30},
        }),
      );
      final ready = await _probe((peer) async {
        var start = 0;
        for (final end in [1, 4, 6, response.length - 5, response.length]) {
          peer.add(response.sublist(start, end));
          await peer.flush();
          start = end;
          if (end != response.length) {
            await Future<void>.delayed(const Duration(milliseconds: 10));
          }
        }
      });
      expect(ready, isTrue);
    },
  );

  test('accepts a string description and hidden players', () async {
    expect(await _send(_response(_status)), isTrue);
  });

  test('rejects invalid and refused ports', () async {
    for (final port in [-1, 0, 65536]) {
      expect(await localServerReady(port), isFalse);
    }
    final server = await ServerSocket.bind(InternetAddress.loopbackIPv4, 0);
    final port = server.port;
    await server.close();
    expect(await localServerReady(port), isFalse);
  });

  test(
    'rejects malformed lengths, wrong packet IDs and invalid UTF-8',
    () async {
      final bytes = ascii.encode(_status);
      final size = bytes.length;
      for (final packet in [
        [0],
        [0x80, 0x80, 0x80],
        [0x80 | (size + 2), 0, 0, size, ...bytes],
        _frame([1, size, ...bytes]),
        _frame([0, 0x80, 0x80, 0x80]),
        _frame([0, size - 1, ...bytes]),
        _frame([0, size, ...bytes, 0]),
        _response(_status)..[3 + _status.indexOf('LAN')] = 0xff,
      ]) {
        expect(await _send(packet), isFalse, reason: '$packet');
      }
    },
  );

  test('rejects invalid JSON and non-status objects', () async {
    for (final text in [
      '{',
      '[]',
      '{}',
      _status.replaceFirst('47', '"47"'),
      _status.replaceFirst('"LAN"', 'false'),
      _status.replaceFirst('{', '{"players":{},'),
    ]) {
      expect(await _send(_response(text)), isFalse, reason: text);
    }
  });

  test('rejects EOF inside the length or body', () async {
    expect(await _send([0x80], close: true), isFalse);
    expect(await _send([10, 0, 8, 123], close: true), isFalse);
  });

  test('rejects an oversized length without waiting for a body', () async {
    expect(
      await _send(_length(100000)).timeout(const Duration(milliseconds: 500)),
      isFalse,
    );
  });

  test('a trickle of bytes cannot extend the overall deadline', () async {
    final ready = await _probe((peer) async {
      peer.add([100, 0, 98]);
      // Finish writing well before the one-second close. Resetting a per-read
      // deadline on the last byte would take at least 1.6 s instead.
      for (var i = 0; i < 3; i++) {
        await Future<void>.delayed(const Duration(milliseconds: 200));
        peer.add([32]);
        await peer.flush();
      }
    }, deadline: const Duration(milliseconds: 1350));
    expect(ready, isFalse);
  });
}
