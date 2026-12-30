import 'dart:async';

// Ply installs this hook in the test zone. Ordinary flutter test never writes images.
Future<void> plyCheckpoint(String name) async {
  final capture =
      Zone.current[#plyCheckpoint] as Future<void> Function(String)?;
  if (capture != null) await capture(name);
}
