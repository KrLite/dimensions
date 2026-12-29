part of 'main.dart';

String _size(int bytes) {
  const units = ['B', 'KiB', 'MiB', 'GiB'];
  var value = bytes.toDouble();
  var index = 0;
  while (value >= 1024 && index < units.length - 1) {
    value /= 1024;
    index++;
  }
  return '${value.toStringAsFixed(index == 0 ? 0 : 1)} ${units[index]}';
}

String _transferSummary(GameSession session) {
  final p = session.progress!;
  final remaining = _size(p.remaining);
  return [
    '${p.verified} / ${p.total}',
    if (p.remaining > 0) t.transfers.remainingSize(remaining: remaining),
    if (session.preparing && session.stopping == null && p.speed > 0)
      t.transfers.verifiedSpeed(speed: _size(p.speed)),
  ].join(t.common.listSeparator);
}

extension _SessionControls on _WorkspaceState {
  Widget sessionTitle(GameSession session) {
    final title = Text(
      session.title,
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: const TextStyle(
        color: Color(0xffffffff),
        fontSize: 24,
        fontWeight: FontWeight.bold,
      ),
    );
    if (!session.development || tabs.clients.length == 1) return title;
    return PopupAnchor(
      bare: true,
      placement: PopupPlacement.overAnchorStart,
      targetBuilder: (open) => Semantics(
        hint: t.common.switchClient,
        child: PressSurface(
          fill: const Color(0x00000000),
          shape: AppShape.all(8),
          onPressed: open,
          child: Row(
            mainAxisSize: MainAxisSize.min,
            spacing: 6,
            children: [
              Flexible(child: title),
              const GlyphIcon(
                Glyphs.chevronDown,
                color: Color(0xffffffff),
                size: 20,
              ),
            ],
          ),
        ),
      ),
      popupBuilder: (_) => PopupMenu(
        items: [
          for (final client in tabs.clients)
            PopupMenuItem(
              label: client.title,
              subtitle: client.indicator,
              checked: client == session,
              onPressed: () => go(client),
            ),
        ],
      ),
    );
  }

  Widget gameControls(GameSession session) {
    final pid = session.gamePid;
    return Wrap(
      spacing: 12,
      children: [
        FilledButton(
          onPressed: pid == null ? null : () => windowAction(session, pid),
          child: Text(t.transfers.showGame),
        ),
        TextButton(
          onPressed: pid == null
              ? null
              : () => windowAction(session, pid, closeGame: true),
          child: Text(t.transfers.requestQuitGame),
        ),
      ],
    );
  }

  Future<void> windowAction(
    GameSession session,
    int pid, {
    bool closeGame = false,
  }) async {
    if (!mounted || !tabs.ownsGame(session, pid)) return;
    if (closeGame) {
      final ok = await showFloatingDialog<bool>(
        context: context,
        child: AlertDialog(
          title: t.transfers.confirmQuitSession(title: session.title),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, true),
              child: Text(t.transfers.quitGame),
            ),
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: Text(t.common.cancel),
            ),
          ],
          child: Text(t.transfers.saveWorldBeforeQuit),
        ),
      );
      if (ok != true || !mounted || !tabs.ownsGame(session, pid)) return;
    }
    await guard(() async {
      const channel = MethodChannel('dev.krlite.dimensions/game-window');
      final recovered = session.recovered;
      if (recovered != null) {
        final active = await runningGames(preview: _preview);
        if (!mounted ||
            !tabs.ownsGame(session, pid) ||
            !active.contains(recovered)) {
          return;
        }
      }
      final accepted = await channel.invokeMethod<bool>(
        closeGame ? 'close' : 'focus',
        recovered == null ? pid : [pid, recovered.started],
      );
      if (accepted != true && mounted && tabs.ownsGame(session, pid)) {
        throw t.transfers.gameWindowUnavailable;
      }
    });
  }

  Widget restartButton(GameSession session, {bool filled = false}) {
    final enabled = tabs.canRestart(session);
    final key = ValueKey((session.paused, enabled));
    final label = Text(session.paused ? t.transfers.resume : t.common.retry);
    final onPressed = enabled ? () => restart(session) : null;
    return filled
        ? FilledButton(key: key, onPressed: onPressed, child: label)
        : TextButton(key: key, onPressed: onPressed, child: label);
  }

  Widget downloads() {
    if (transfers.jobs.isEmpty && tabs.sessions.isEmpty && completed.isEmpty) {
      return Center(child: Text(t.transfers.noDownloads));
    }
    return Align(
      alignment: Alignment.topCenter,
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 680),
        child: ListView(
          padding: const EdgeInsets.all(20),
          children: [
            if (transfers.jobs.isNotEmpty) PackDownloads(manager: transfers),
            for (final session in tabs.sessions.values)
              Padding(
                key: ObjectKey(session),
                padding: const EdgeInsets.only(bottom: 10),
                child: Card(
                  inert: true,
                  isError: session.failure != null,
                  child: Column(
                    children: [
                      ListRow(
                        title: Text(
                          session.title,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                        ),
                        subtitle: Text(session.stageText),
                        trailing: session.running
                            ? null
                            : TextButton(
                                onPressed: () => go(session),
                                child: Text(t.common.details),
                              ),
                      ),
                      if (session.running)
                        gameControls(session)
                      else ...[
                        if (session.progress case final event?
                            when session.failure == null && event.total > 0)
                          Padding(
                            padding: const EdgeInsets.symmetric(horizontal: 16),
                            child: Column(
                              spacing: 8,
                              crossAxisAlignment: CrossAxisAlignment.start,
                              children: [
                                LinearProgressIndicator(
                                  value: event.verified / event.total,
                                ),
                                Text(_transferSummary(session)),
                              ],
                            ),
                          ),
                        Wrap(
                          spacing: 12,
                          children: [
                            if (session.failure != null || session.paused)
                              restartButton(session)
                            else if (session.canPause &&
                                session.stopping == null)
                              TextButton(
                                key: const ValueKey('pause'),
                                onPressed: () =>
                                    stop(session, SessionStop.pause),
                                child: Text(t.common.pause),
                              ),
                            if (session.removable)
                              TextButton(
                                onPressed: () => close(session),
                                child: Text(
                                  session.queued
                                      ? t.common.cancel
                                      : t.common.remove,
                                ),
                              )
                            else if (session.canCancel &&
                                session.stopping == null)
                              TextButton(
                                onPressed: () =>
                                    stop(session, SessionStop.cancel),
                                child: Text(t.common.cancel),
                              ),
                          ],
                        ),
                      ],
                    ],
                  ),
                ),
              ),
            for (final name in completed)
              ListRow(title: Text(name), trailing: Text(t.transfers.verified)),
          ],
        ),
      ),
    );
  }
}
