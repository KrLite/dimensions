import 'dart:io';

// A separate process is required: Rust resolves its data path from the OS,
// not Dart's IOOverrides. Never run writes against a developer's preview.
Future<void> main() async {
  if (!Platform.isMacOS && !Platform.isLinux) {
    throw UnsupportedError('Requires a HOME-based application data directory');
  }
  final sandbox = await Directory.systemTemp.createTemp('dimensions-library-');
  final home = Platform.environment['HOME']!;
  try {
    for (final phase in ['create', 'reopen', 'workspace', 'branch-reopen']) {
      final test = await Process.start(
        'flutter',
        [
          'test',
          '--no-pub',
          '--dart-define=DIMENSIONS_PREVIEW=true',
          '--reporter',
          'expanded',
          'tool/native_library_test.dart',
        ],
        workingDirectory: File.fromUri(Platform.script).parent.parent.path,
        mode: ProcessStartMode.inheritStdio,
        environment: {
          'HOME': sandbox.path,
          'XDG_DATA_HOME': sandbox.path,
          'DIMENSIONS_TEST_HOME': sandbox.path,
          'DIMENSIONS_PHASE': phase,
          'PUB_CACHE': Platform.environment['PUB_CACHE'] ?? '$home/.pub-cache',
          'RUSTUP_HOME': Platform.environment['RUSTUP_HOME'] ?? '$home/.rustup',
          'CARGO_HOME': Platform.environment['CARGO_HOME'] ?? '$home/.cargo',
          'FLUTTER_SUPPRESS_ANALYTICS': 'true',
        },
      );
      exitCode = await test.exitCode;
      if (exitCode != 0) return;
    }
  } finally {
    await sandbox.delete(recursive: true);
  }
}
