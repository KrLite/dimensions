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

String _transferSummary(_Session session) {
  final p = session.progress!;
  final remaining = _size(p.remaining);
  return [
    '${p.verified} / ${p.total}',
    if (p.remaining > 0) tr('$remaining left', '$remaining 待下载'),
    if (session.preparing && session.stopping == null && p.speed > 0)
      tr('${_size(p.speed)}/s verified', '已校验 ${_size(p.speed)}/秒'),
  ].join(' · ');
}

extension _SessionControls on _WorkspaceState {
  Widget gameControls(_Session session) {
    final pid = session.gamePid;
    return Wrap(
      spacing: 12,
      children: [
        FilledButton(
          onPressed: pid == null ? null : () => windowAction(session, pid),
          child: Text(tr('Show Game', '显示游戏')),
        ),
        TextButton(
          onPressed: pid == null
              ? null
              : () => windowAction(session, pid, closeGame: true),
          child: Text(tr('Quit Game…', '退出游戏…')),
        ),
      ],
    );
  }

  Future<void> windowAction(
    _Session session,
    int pid, {
    bool closeGame = false,
  }) async {
    if (!mounted || !tabs.ownsGame(session, pid)) return;
    if (closeGame) {
      final ok = await showFloatingDialog<bool>(
        context: context,
        child: AlertDialog(
          title: tr('Quit ${session.title}?', '退出 ${session.title}？'),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, true),
              child: Text(tr('Quit Game', '退出游戏')),
            ),
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: Text(tr('Cancel', '取消')),
            ),
          ],
          child: Text(
            tr(
              'Save your world first. Dimensions will ask Minecraft to quit.',
              '请先在游戏内保存世界。Dimensions 将请求游戏正常退出。',
            ),
          ),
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
        throw tr(
          'Game window unavailable. Use the system window switcher.',
          '暂时无法操作游戏窗口，请通过系统切换窗口。',
        );
      }
    });
  }

  Widget downloads() {
    if (tabs.sessions.isEmpty && completed.isEmpty) {
      return Center(child: Text(tr('No downloads', '暂无下载任务')));
    }
    return Align(
      alignment: Alignment.topCenter,
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 680),
        child: ListView(
          padding: const EdgeInsets.all(20),
          children: [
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
                                child: Text(tr('Details', '详情')),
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
                            if (session.failure != null)
                              TextButton(
                                key: ValueKey(('retry', tabs.preparing)),
                                onPressed: tabs.preparing
                                    ? null
                                    : () => retry(session),
                                child: Text(tr('Retry', '重试')),
                              )
                            else if (session.paused)
                              TextButton(
                                key: ValueKey(('resume', tabs.preparing)),
                                onPressed: tabs.preparing
                                    ? null
                                    : () => resume(session),
                                child: Text(tr('Resume', '继续')),
                              )
                            else if (session.canPause &&
                                session.stopping == null)
                              TextButton(
                                key: const ValueKey('pause'),
                                onPressed: () => stop(session, _Stop.pause),
                                child: Text(tr('Pause', '暂停')),
                              ),
                            if (session.paused || session.failure != null)
                              TextButton(
                                onPressed: () => close(session),
                                child: Text(tr('Remove', '移除')),
                              )
                            else if (session.canCancel &&
                                session.stopping == null)
                              TextButton(
                                onPressed: () => stop(session, _Stop.cancel),
                                child: Text(tr('Cancel', '取消')),
                              ),
                          ],
                        ),
                      ],
                    ],
                  ),
                ),
              ),
            for (final name in completed)
              ListRow(title: Text(name), trailing: Text(tr('Verified', '已验证'))),
          ],
        ),
      ),
    );
  }
}
