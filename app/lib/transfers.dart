part of 'main.dart';

String _transferSummary(GameSession session, {bool includeCount = true}) {
  final p = session.progress!;
  return [
    if (includeCount) '${p.verified} / ${p.total}',
    if (p.remaining > 0)
      t.transfers.remainingSize(remaining: transferSize(p.remaining)),
    if (session.preparing && session.stopping == null && p.speed > 0)
      t.transfers.verifiedSpeed(speed: transferSize(p.speed)),
  ].join(t.common.listSeparator);
}

extension _SessionControls on _WorkspaceState {
  Widget sessionTitle(GameSession session) {
    return Text(
      session.title,
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: const TextStyle(
        color: Color(0xffffffff),
        fontSize: 24,
        fontWeight: FontWeight.bold,
      ),
    );
  }

  List<Widget> gameControls(GameSession session) {
    if (session.temporarilyUnconfirmed) {
      return [
        TransferAction(
          t.transfers.recheck,
          Tabler.refresh,
          onPressed: recheckSessions,
        ),
      ];
    }
    final pid = session.gamePid;
    return [
      TransferAction(
        t.transfers.requestQuitGame,
        Tabler.power,
        secondary: true,
        onPressed: pid == null
            ? null
            : () => windowAction(session, pid, closeGame: true),
      ),
      TransferAction(
        t.transfers.showGame,
        Tabler.deviceGamepad2,
        onPressed: pid == null ? null : () => windowAction(session, pid),
      ),
    ];
  }

  Future<void> windowAction(
    GameSession session,
    int pid, {
    bool closeGame = false,
  }) async {
    if (!mounted || !tabs.ownsGame(session, pid)) return;
    if (closeGame) {
      final ok = await showAppDialog<bool>(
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
      final verified = await tabs.verifyWindow(session, pid);
      if (!mounted || verified == null || !tabs.ownsGame(session, pid)) return;
      final accepted = await channel.invokeMethod<bool>(
        closeGame ? 'close' : 'focus',
        [pid, verified.started],
      );
      if (accepted != true && mounted && tabs.ownsGame(session, pid)) {
        throw t.transfers.gameWindowUnavailable;
      }
    });
  }

  Widget restartButton(GameSession session) {
    final repair = session.needsFiles;
    final (label, icon) = switch (session) {
      _ when repair => (t.sessions.repairFiles, Tabler.download),
      _ when session.paused => (t.transfers.resume, Tabler.playerPlayFilled),
      _ => (t.common.retry, Tabler.reload),
    };
    return TransferAction(
      label,
      icon,
      onPressed: tabs.canRestart(session)
          ? () => restart(session, repair: repair)
          : null,
    );
  }

  Widget sessionCard(GameSession session) {
    final locked = session.running || session.temporarilyUnconfirmed;
    final failed = session.failure != null;
    final progress = session.progress;
    final showProgress =
        !locked && !failed && progress != null && progress.total > 0;
    final summary = showProgress
        ? _transferSummary(session, includeCount: false)
        : '';
    final canStop = session.stopping == null && !locked;
    return TransferCard(
      icon: InstanceIcon(
        libraryKey.currentState?.layouts[session.row.id]?.icon ?? 'grass',
        preview: _preview,
        size: TransferCard.iconSize,
      ),
      title: session.title,
      status: session.stageText,
      failed: failed && !session.needsFiles,
      count: showProgress ? '${progress.verified} / ${progress.total}' : null,
      onDetails: () => go(session, showClient: false),
      onPause: canStop && session.canPause
          ? () => stop(session, SessionStop.pause)
          : null,
      onCancel: !canStop
          ? null
          : session.queued
          ? () => close(session)
          : session.canCancel
          ? () => stop(session, SessionStop.cancel)
          : null,
      body: failed
          ? MarqueeLine(
              session.failure!,
              style: AppTextStyle.footnote.of(context),
            )
          : showProgress
          ? Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              spacing: 8,
              children: [
                LinearProgressIndicator(
                  value: progress.verified / progress.total,
                ),
                if (summary.isNotEmpty)
                  MarqueeLine(
                    summary,
                    style: AppTextStyle.footnote.of(context),
                  ),
              ],
            )
          : null,
      actions: [
        if (locked)
          ...gameControls(session)
        else ...[
          if (session.removable && !session.queued)
            TransferAction(
              session.needsFiles ? t.common.cancel : t.common.remove,
              session.needsFiles ? Tabler.x : Tabler.trash,
              secondary: true,
              onPressed: () => close(session),
            ),
          if (failed || session.paused) restartButton(session),
        ],
      ],
    );
  }

  Widget downloads() {
    if (transfers.jobs.isEmpty && tabs.sessions.isEmpty) {
      return Padding(
        padding: const EdgeInsets.only(top: _drawerHeaderHeight),
        child: EmptyState(t.transfers.noDownloads, icon: Tabler.download),
      );
    }
    return Align(
      alignment: Alignment.topCenter,
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 680),
        child: ListView(
          padding: const EdgeInsets.fromLTRB(
            20,
            _drawerHeaderHeight + 20,
            20,
            20,
          ),
          children: [
            if (transfers.jobs.isNotEmpty) PackDownloads(manager: transfers),
            for (final session in tabs.sessions.values)
              Padding(
                key: ObjectKey(session),
                padding: const EdgeInsets.only(bottom: 10),
                child: sessionCard(session),
              ),
          ],
        ),
      ),
    );
  }
}
