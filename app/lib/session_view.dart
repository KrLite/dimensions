part of 'main.dart';

extension _SessionView on _WorkspaceState {
  Widget sessionView(GameSession session) {
    final row =
        rows.where((r) => r.id == session.row.id).firstOrNull ?? session.row;
    final hasLog = session.progress?.stage == Stage.running;
    final fade = Motion.fadesOnly(context);
    final duration = fade
        ? const Duration(milliseconds: 100)
        : context.motionDuration(const Duration(milliseconds: 180));
    final progress = AnimatedSwitcher(
      key: ValueKey(duration),
      duration: duration,
      child: _sessionProgress(session),
    );
    return Padding(
      padding: const EdgeInsets.all(14),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _sessionHero(session, row, duration),
          if (fade)
            progress
          else
            MotionSize(duration: duration, child: progress),
          if (session.needsFiles)
            Padding(
              padding: const EdgeInsets.fromLTRB(4, 12, 4, 0),
              child: Semantics(liveRegion: true, child: Text(session.failure!)),
            )
          else if (session.failure case final failure?)
            _sessionFailure(failure, hasLog: hasLog),
          if (hasLog)
            Expanded(
              child: Semantics(
                container: true,
                label: t.library.logs,
                child: _Logs(
                  key: ValueKey((
                    session,
                    session.failure,
                    modRevision[row.id],
                  )),
                  row: row,
                  locked:
                      tabs.preparing ||
                      session.running ||
                      session.temporarilyUnconfirmed,
                  live: session.running && !session.temporarilyUnconfirmed,
                  submit: submitDownload,
                ),
              ),
            )
          else if (session.failure == null)
            Expanded(
              child: EmptyState(
                t.common.noSessionLogYet,
                icon: Tabler.terminal,
              ),
            ),
        ],
      ),
    );
  }

  Widget _sessionFailure(String failure, {required bool hasLog}) {
    final detail = Padding(
      padding: const EdgeInsets.only(top: 10),
      child: Card(
        inert: true,
        isError: true,
        padding: const EdgeInsets.all(14),
        child: SingleChildScrollView(
          child: Semantics(
            liveRegion: true,
            child: SelectionArea(child: Text(failure)),
          ),
        ),
      ),
    );
    return hasLog
        ? ConstrainedBox(
            constraints: const BoxConstraints(maxHeight: 104),
            child: detail,
          )
        : Flexible(child: detail);
  }

  Widget _sessionHero(GameSession session, Instance row, Duration duration) {
    return ClipRRect(
      borderRadius: BorderRadius.circular(20),
      child: Stack(
        children: [
          Positioned.fill(child: InstanceArt(row: row)),
          const Positioned.fill(
            child: DecoratedBox(
              decoration: BoxDecoration(
                gradient: LinearGradient(
                  begin: Alignment.topCenter,
                  end: Alignment.bottomCenter,
                  colors: [
                    Color(0xb0000000),
                    Color(0x90000000),
                    Color(0xb0000000),
                  ],
                ),
              ),
            ),
          ),
          Padding(
            padding: const EdgeInsets.all(12),
            child: Column(
              spacing: 16,
              children: [
                _sessionIdentity(session, row),
                _sessionStatus(session, duration),
              ],
            ),
          ),
        ],
      ),
    );
  }

  Widget _sessionIdentity(GameSession session, Instance row) {
    final mode = session.modeLabel;
    final account = session.account?.name;
    final target = session.worldName ?? session.server;
    Widget metadata(Glyph icon, String label, {String? trailing}) => Row(
      mainAxisSize: MainAxisSize.min,
      spacing: 8,
      children: [
        GlyphIcon(icon, size: 16, color: Colors.white),
        Flexible(child: TooltipLabel(label, maxLines: 1)),
        if (trailing != null) Text(trailing),
      ],
    );
    return DefaultTextStyle(
      style: context.listSubtitleStyle.copyWith(color: Colors.white),
      child: Row(
        spacing: 10,
        children: [
          ClipRSuperellipse(
            borderRadius: AppRadius.md,
            child: InstanceIcon(
              libraryKey.currentState?.layouts[row.id]?.icon ?? 'grass',
              size: 54,
              preview: _preview,
            ),
          ),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              spacing: 2,
              children: [
                Semantics(
                  header: true,
                  child: Tooltip(
                    message: session.title,
                    excludeFromSemantics: true,
                    child: sessionTitle(session),
                  ),
                ),
                TooltipLabel(_description(row), maxLines: 1),
              ],
            ),
          ),
          if (account != null || mode != null || target != null)
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.end,
                spacing: 4,
                children: [
                  if (account != null)
                    metadata(Tabler.user, account, trailing: mode)
                  else if (mode != null)
                    Text(mode),
                  if (target != null) metadata(Tabler.world, target),
                ],
              ),
            ),
        ],
      ),
    );
  }

  Widget _sessionStatus(GameSession session, Duration duration) => Row(
    spacing: 12,
    children: [
      Expanded(
        child: Semantics(
          liveRegion: true,
          child: Text(
            session.stageText,
            style: AppTextStyle.title3
                .of(context, emphasized: true)
                .copyWith(color: Colors.white),
          ),
        ),
      ),
      Expanded(
        child: ConstrainedBox(
          constraints: const BoxConstraints(minHeight: 36),
          child: AnimatedSwitcher(
            key: ValueKey(duration),
            duration: duration,
            switchInCurve: Curves.easeOutCubic,
            switchOutCurve: Curves.easeInCubic,
            layoutBuilder: (current, previous) => Stack(
              alignment: Alignment.centerRight,
              children: [
                for (final old in previous)
                  ExcludeSemantics(
                    child: ExcludeFocus(child: IgnorePointer(child: old)),
                  ),
                ?current,
              ],
            ),
            child: _sessionActions(session),
          ),
        ),
      ),
    ],
  );

  Widget? _sessionActions(GameSession session) {
    final game = session.running || session.temporarilyUnconfirmed;
    if (!game && !session.canCancel && !session.removable) return null;
    final removable = session.removable;
    final stopping = session.stopping != null;
    final failed = session.failure != null;
    return Wrap(
      key: ValueKey((
        game,
        session.temporarilyUnconfirmed,
        failed,
        session.paused,
        session.canPause,
        stopping,
      )),
      alignment: WrapAlignment.end,
      spacing: 8,
      runSpacing: 8,
      children: game
          ? gameControls(session)
          : [
              TransferAction(
                failed && !session.needsFiles
                    ? t.common.close
                    : t.common.cancel,
                Tabler.x,
                secondary: true,
                onPressed: stopping
                    ? null
                    : removable
                    ? () => close(session)
                    : () => stop(session, SessionStop.cancel),
              ),
              if (failed || session.paused)
                restartButton(session)
              else if (session.canPause)
                TransferAction(
                  t.common.pause,
                  Tabler.playerPause,
                  onPressed: stopping
                      ? null
                      : () => stop(session, SessionStop.pause),
                ),
            ],
    );
  }

  Widget? _sessionProgress(GameSession session) {
    final event = session.progress;
    final measured = event != null && event.total > 0;
    if (!session.preparing &&
        !((session.paused || session.queued) && measured)) {
      return null;
    }
    final style = context.listSubtitleStyle;
    final duration = Motion.fadesOnly(context)
        ? Duration.zero
        : context.motionDuration(const Duration(milliseconds: 160));
    return Padding(
      key: ValueKey(measured),
      padding: const EdgeInsets.fromLTRB(4, 14, 4, 0),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: 8,
        children: [
          if (measured) ...[
            if (duration == Duration.zero)
              LinearProgressIndicator(value: event.verified / event.total)
            else
              TweenAnimationBuilder<double>(
                key: ValueKey(event.stage),
                tween: Tween(end: event.verified / event.total),
                duration: duration,
                curve: Curves.easeOutCubic,
                builder: (_, value, _) => LinearProgressIndicator(value: value),
              ),
            Wrap(
              alignment: WrapAlignment.spaceBetween,
              spacing: 16,
              children: [
                Text('${event.verified} / ${event.total}', style: style),
                if (event.remaining > 0)
                  Text(
                    t.transfers.remainingSize(
                      remaining: transferSize(event.remaining),
                    ),
                    style: style,
                  ),
                if (session.preparing &&
                    session.stopping == null &&
                    event.speed > 0)
                  Text(
                    t.transfers.verifiedSpeed(speed: transferSize(event.speed)),
                    style: style,
                  ),
              ],
            ),
          ] else
            TickerMode(
              enabled: duration != Duration.zero,
              child: const LinearProgressIndicator(),
            ),
        ],
      ),
    );
  }
}
