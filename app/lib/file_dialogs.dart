import 'dart:async';

import 'package:file_selector/file_selector.dart' as selector;
import 'package:flutter/foundation.dart';
import 'package:flutter/scheduler.dart';

export 'package:file_selector/file_selector.dart'
    show FileSaveLocation, XFile, XTypeGroup;

Future<selector.XFile?> openFile({
  List<selector.XTypeGroup> acceptedTypeGroups = const [],
  String? initialDirectory,
  String? confirmButtonText,
}) => runFileDialog(
  () => selector.openFile(
    acceptedTypeGroups: acceptedTypeGroups,
    initialDirectory: initialDirectory,
    confirmButtonText: confirmButtonText,
  ),
);

Future<String?> getDirectoryPath({
  String? initialDirectory,
  String? confirmButtonText,
  bool? canCreateDirectories,
}) => runFileDialog(
  () => selector.getDirectoryPath(
    initialDirectory: initialDirectory,
    confirmButtonText: confirmButtonText,
    canCreateDirectories: canCreateDirectories,
  ),
);

Future<selector.FileSaveLocation?> getSaveLocation({
  List<selector.XTypeGroup> acceptedTypeGroups = const [],
  String? initialDirectory,
  String? suggestedName,
  String? confirmButtonText,
  bool? canCreateDirectories,
}) => runFileDialog(
  () => selector.getSaveLocation(
    acceptedTypeGroups: acceptedTypeGroups,
    initialDirectory: initialDirectory,
    suggestedName: suggestedName,
    confirmButtonText: confirmButtonText,
    canCreateDirectories: canCreateDirectories,
  ),
);

@visibleForTesting
Future<T?> runFileDialog<T>(Future<T?> Function() open) {
  if (kIsWeb || defaultTargetPlatform != TargetPlatform.macOS) return open();
  return _showMacDialog(open);
}

bool _showing = false;

Future<T?> _showMacDialog<T>(Future<T?> Function() open) async {
  if (_showing) return null;
  _showing = true;
  try {
    final scheduler = SchedulerBinding.instance;
    if (scheduler.framesEnabled) await _finishFeedback(scheduler);
    return await open();
  } finally {
    _showing = false;
  }
}

// AppKit can block Flutter on launch. Give Prism's release (50–250 ms) or
// menu shrink (200 ms) a chance to paint, even if it starts during rebuild.
Future<void> _finishFeedback(SchedulerBinding scheduler) {
  final ready = Completer<void>();
  // Unrelated tickers can run forever, and frames can stop altogether.
  final deadline = Timer(const Duration(milliseconds: 300), ready.complete);
  void afterFrame(Duration _) {
    if (ready.isCompleted) return;
    if (scheduler.transientCallbackCount > 0) {
      scheduler.addPostFrameCallback(afterFrame);
      return;
    }
    deadline.cancel();
    ready.complete();
  }

  scheduler.addPostFrameCallback(afterFrame);
  scheduler.ensureVisualUpdate();
  return ready.future;
}
