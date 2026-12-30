part of 'main.dart';

final class _WorkspaceSessionRuntime implements SessionRuntime {
  const _WorkspaceSessionRuntime({
    required this.preview,
    required this.navigation,
  });
  final SessionNavigation? navigation;

  final bool preview;

  @override
  Stream<Progress> launchEvents(GameSession session) {
    Stream<Progress> start(String? ticket) => launch(
      navigation: ticket,
      id: session.row.id,
      preview: preview,
      account: session.account?.id,
      demo: session.demo,
      offline: session.offline,
      repair: session._repair,
      mirror: session.mirror,
      server: session.server,
      worldId: session.world?.worldId,
    );
    if (session.verify || session.demo) return start(null);
    return navigation?.launchFor(session.row, start) ?? start(null);
  }

  @override
  Future<bool> stop(GameSession session) => cancelLaunch(id: session.row.id);

  @override
  Future<List<SessionRecoveryResult>> recover(
    List<SessionRecoveryTarget> targets,
  ) async {
    final probes = await sessionProbes(
      preview: preview,
      tracked: [
        for (final target in targets)
          TrackedSession(id: target.session.row.id, attempt: target.attempt),
      ],
    );
    return [for (final target in targets) _result(target, probes)];
  }

  static SessionRecoveryResult _result(
    SessionRecoveryTarget target,
    List<SessionProbe> probes,
  ) {
    final sameId = probes
        .where((probe) => probe.id == target.session.row.id)
        .toList();
    final exact = target.attempt == null
        ? sameId
                  .where((probe) => SessionProcess.fromProbe(probe) != null)
                  .firstOrNull ??
              sameId.firstOrNull
        : sameId.where((probe) => probe.attempt == target.attempt).firstOrNull;
    if (exact == null) {
      return SessionRecoveryResult.temporarilyUnconfirmed(target);
    }
    switch (exact.ownership) {
      case SessionOwnership.owned:
        final owned = SessionProcess.fromProbe(exact);
        return owned == null
            ? SessionRecoveryResult.temporarilyUnconfirmed(target)
            : SessionRecoveryResult.running(target, owned);
      case SessionOwnership.unconfirmed:
        return SessionRecoveryResult.temporarilyUnconfirmed(target);
      case SessionOwnership.ended:
        if (exact.settlement == SessionSettlement.pending) {
          return SessionRecoveryResult.ended(target, settled: false);
        }
        final replacement = sameId
            .where((probe) => probe.attempt != exact.attempt)
            .map(SessionProcess.fromProbe)
            .nonNulls
            .firstOrNull;
        if (replacement != null) {
          return SessionRecoveryResult.ended(target, replacement: replacement);
        }
        final mayStillExist = sameId.any(
          (probe) =>
              probe.attempt != exact.attempt &&
              (probe.ownership != SessionOwnership.ended ||
                  probe.settlement == SessionSettlement.pending),
        );
        return mayStillExist
            ? SessionRecoveryResult.temporarilyUnconfirmed(target)
            : SessionRecoveryResult.ended(target);
    }
  }
}
