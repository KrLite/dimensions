import 'dart:async';
import 'dart:convert';

import 'package:flutter/services.dart';

import 'src/rust/api.dart' show Instance, Progress, Stage;

const gameNavigationAvailable = bool.fromEnvironment(
  'DIMENSIONS_GAME_NAVIGATION',
);

enum GameLink { foreground, background, disconnected }

/// One native listener per live launch, never reused by a retry or recovery.
final class SessionNavigation {
  SessionNavigation(this._onReturn, this._onState);

  static const channel = MethodChannel('dev.krlite.dimensions/game-window');
  final void Function(String instance, String attempt, int pid, GameLink state)
  _onState;
  final void Function(String instance, String attempt, int pid) _onReturn;
  final _bindings = <String, ({String instance, String attempt, int pid})>{};
  final _listeners = <String>{};
  bool _disposed = false;

  void listen() {
    channel.setMethodCallHandler((call) async {
      if (call.arguments case {'attempt': String key, 'pid': int pid}) {
        final binding = _bindings[key];
        if (binding == null || binding.pid != pid) return;
        switch (call.method) {
          case 'navigationReturn':
            _onReturn(binding.instance, binding.attempt, pid);
          case 'navigationState':
            final state = switch (call.arguments['state']) {
              'foreground' => GameLink.foreground,
              'background' => GameLink.background,
              'disconnected' => GameLink.disconnected,
              _ => null,
            };
            if (state != null) {
              _onState(binding.instance, binding.attempt, pid, state);
            }
          default:
            throw MissingPluginException();
        }
      }
    });
  }

  void dispose() {
    _disposed = true;
    channel.setMethodCallHandler(null);
    _bindings.clear();
    for (final key in _listeners.toList()) {
      unawaited(_end(key));
    }
  }

  Future<void> _end(String key) async {
    if (!_listeners.remove(key)) return;
    await channel.invokeMethod<void>('endNavigation', key);
  }

  Stream<Progress> launchFor(
    Instance row,
    Stream<Progress> Function(String? navigation) start,
  ) async* {
    if (row.gameNavigation != true) {
      yield* start(null);
      return;
    }
    final ticket = await channel.invokeMapMethod<String, Object?>(
      'prepareNavigation',
    );
    if (ticket == null) {
      if (!_disposed) yield* start(null);
      return;
    }
    final key = ticket['attempt'] as String;
    _listeners.add(key);
    try {
      if (_disposed) return;
      await for (final event in start(jsonEncode(ticket))) {
        if (_disposed) return;
        if (event.stage == Stage.running &&
            event.pid > 0 &&
            event.attempt != null) {
          final bound = await channel.invokeMethod<bool>('bindNavigation', {
            'attempt': key,
            'pid': event.pid,
          });
          if (bound == true && !_disposed) {
            _bindings[key] = (
              instance: row.id,
              attempt: event.attempt!,
              pid: event.pid,
            );
          } else {
            await _end(key);
          }
        }
        yield event;
      }
    } finally {
      _bindings.remove(key);
      await _end(key);
    }
  }
}
