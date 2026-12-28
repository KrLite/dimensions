import 'package:dimensions/main.dart' show DeveloperSettings;
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('main menu launches omit the server', () {
    expect(DeveloperSettings(2, '2048').launch, (
      count: 2,
      memory: 2048,
      server: null,
    ));
  });

  test('local launches accept inclusive limits and normalize ports', () {
    expect(DeveloperSettings(2, '1024', '1').launch, (
      count: 2,
      memory: 1024,
      server: 'localhost:1',
    ));
    expect(DeveloperSettings(4, '8192', '65535').launch, (
      count: 4,
      memory: 8192,
      server: 'localhost:65535',
    ));
    expect(
      DeveloperSettings(3, '1536', '025565').launch?.server,
      'localhost:25565',
    );
  });

  test('memory warnings require a known, strictly exceeded limit', () {
    final pair = DeveloperSettings(2, '1024', '1');
    expect(pair.total, 2048);
    expect(pair.exceeds(0), isFalse);
    expect(pair.exceeds(2048), isFalse);
    final four = DeveloperSettings(4, '8192', '65535');
    expect(four.total, 32768);
    expect(four.exceeds(32767), isTrue);
  });

  test('both launch modes reject invalid counts and memory', () {
    for (final port in [null, '25565']) {
      for (final count in [1, 5]) {
        expect(DeveloperSettings(count, '2048', port).launch, isNull);
      }
      for (final memory in ['1023', '8193', '1.5', '']) {
        expect(DeveloperSettings(2, memory, port).launch, isNull);
      }
    }
  });

  test('an invalid local port never falls back to the main menu', () {
    for (final port in ['', '0', '65536', '-1', '0xff', 'example.org:25565']) {
      expect(DeveloperSettings(2, '2048', port).launch, isNull, reason: port);
    }
  });
}
