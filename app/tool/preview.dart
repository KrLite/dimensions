import 'dart:async';
import 'dart:io';

// Flutter installs SIGUSR1 only after creating --pid-file. Keep its interactive
// terminal attached so r, R and q still work without competing stdin readers.
Future<void> main() async {
  final app = File.fromUri(Platform.script).parent.parent;
  final temp = await Directory.systemTemp.createTemp('dimensions-preview-');
  final pidFile = File('${temp.path}/flutter.pid');
  Timer? debounce;
  final changes = Directory('${app.path}/lib').watch(recursive: true).listen((
    event,
  ) {
    final destination = event is FileSystemMoveEvent ? event.destination : null;
    if (!(destination ?? event.path).endsWith('.dart')) return;
    debounce?.cancel();
    debounce = Timer(const Duration(milliseconds: 250), () {
      try {
        final pid = int.tryParse(pidFile.readAsStringSync().trim());
        if (pid != null && pid > 0) Process.killPid(pid, ProcessSignal.sigusr1);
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
