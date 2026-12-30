import 'dart:async';
import 'dart:io';

// The native dispatcher is fixed for the lifetime of the process. Reloading
// new Dart call IDs into that dispatcher can invoke an unrelated operation.
class PreviewBridge {
  PreviewBridge(this.directory) : _initial = _snapshot(directory);
  final Directory directory;
  final Map<String, String> _initial;

  static Map<String, String> _snapshot(Directory directory) => {
    for (final file in directory.listSync(recursive: true).whereType<File>())
      if (file.path.endsWith('.dart')) file.path: file.readAsStringSync(),
  };

  bool get canReload {
    try {
      final files = _snapshot(directory);
      return files.length == _initial.length &&
          files.entries.every((file) => _initial[file.key] == file.value);
    } on FileSystemException {
      return false;
    }
  }
}

// Flutter installs SIGUSR1 only after creating --pid-file. Keep its interactive
// terminal attached so r, R and q still work without competing stdin readers.
Future<void> main() async {
  final app = File.fromUri(Platform.script).parent.parent;
  final bridge = PreviewBridge(Directory('${app.path}/lib/src/rust'));
  var paused = false;
  final temp = await Directory.systemTemp.createTemp('dimensions-preview-');
  final pidFile = File('${temp.path}/flutter.pid');
  Timer? debounce;
  final changes = Directory('${app.path}/lib').watch(recursive: true).listen((
    event,
  ) {
    final destination = event is FileSystemMoveEvent ? event.destination : null;
    if (paused || !(destination ?? event.path).endsWith('.dart')) return;
    debounce?.cancel();
    debounce = Timer(const Duration(milliseconds: 250), () {
      try {
        final pid = int.tryParse(pidFile.readAsStringSync().trim());
        if (pid == null || pid <= 0) return;
        if (!bridge.canReload) {
          paused = true;
          stderr.writeln(
            'Native bridge changed. Hot reload paused. Quit and restart the preview to rebuild Rust.',
          );
          return;
        }
        Process.killPid(pid, ProcessSignal.sigusr1);
      } on PathNotFoundException {
        // Flutter is still starting or already shutting down.
      }
    });
  });
  try {
    final flutter = await Process.start(
      'flutter',
      [
        'run',
        '-d',
        'macos',
        '--debug',
        '--dart-define=DIMENSIONS_PREVIEW=true',
        '--pid-file=${pidFile.path}',
      ],
      workingDirectory: app.path,
      mode: ProcessStartMode.inheritStdio,
    );
    exitCode = await flutter.exitCode;
  } finally {
    await changes.cancel();
    debounce?.cancel();
    await temp.delete(recursive: true);
  }
}
