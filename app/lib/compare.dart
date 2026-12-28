part of 'main.dart';

class ComparedLog {
  ComparedLog(this.client) : run = client.progress!, failure = client.failure;

  final GameSession client;
  final Progress run;
  final String? failure;
  LogTail? tail;
  bool reading = false, readFailed = false, following = true;
  int view = 0;

  // Retry mutates the same session, and a failed process needs one final read.
  bool get current =>
      identical(client.progress, run) && client.failure == failure;

  void seek(int? line) {
    tail?.origin = line;
    following = line == null;
    view++;
  }

  bool accept(SessionReport? report) {
    if (!current || !following) return false;
    if (report == null) {
      if (readFailed) return false;
      readFailed = true;
      return true;
    }
    final next =
        tail?.advance(report, atBottom: following) ??
        LogTail(report, live: true);
    if (next == tail && !readFailed) return false;
    tail = next;
    readFailed = false;
    return true;
  }
}

class LogComparison {
  (GameSession, GameSession)? pair;
  final logs = <GameSession, ComparedLog>{};

  void update(List<GameSession> clients) {
    if (clients.length < 2) {
      pair = null;
      logs.clear();
      return;
    }
    final previous = pair;
    final left = clients.contains(previous?.$1)
        ? previous!.$1
        : clients.firstWhere((c) => c != previous?.$2);
    final right = clients.contains(previous?.$2)
        ? previous!.$2
        : clients.firstWhere((c) => c != left);
    pair = (left, right);

    // A queued or preparing client may still have a previous launcher's log.
    // Only the visible pair is polled; keep final reports for all failed runs.
    bool needsLog(GameSession c) =>
        c.progress?.stage == Stage.running &&
        (c == left || c == right || c.failure != null);
    logs.removeWhere(
      (c, log) => !clients.contains(c) || !needsLog(c) || !log.current,
    );
    for (final c in clients) {
      if (needsLog(c)) logs.putIfAbsent(c, () => ComparedLog(c));
    }
  }
}

String? compareFailure(GameSession client, LogTail? tail) {
  if (tail?.issue case final issue?) {
    return '${issue.parent} → ${issue.target} ${issue.constraint}';
  }
  if (tail != null && tail.advice.isNotEmpty) return tail.advice;
  if (client.failure != null) return client.failure;
  return null;
}

class _CompareLogs extends StatefulWidget {
  const _CompareLogs({required this.clients, required this.onClose});

  final List<GameSession> clients;
  final VoidCallback onClose;

  @override
  State<_CompareLogs> createState() => _CompareLogsState();
}

class _CompareLogsState extends State<_CompareLogs> {
  final comparison = LogComparison();
  late final Timer timer;

  @override
  void initState() {
    super.initState();
    sync();
    timer = Timer.periodic(const Duration(seconds: 1), (_) {
      for (final log in comparison.logs.values) {
        if (log.failure == null && log.following) read(log);
      }
    });
  }

  @override
  void didUpdateWidget(_CompareLogs oldWidget) {
    super.didUpdateWidget(oldWidget);
    sync();
  }

  @override
  void dispose() {
    timer.cancel();
    super.dispose();
  }

  void sync() {
    comparison.update(widget.clients);
    if (comparison.pair == null) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted && comparison.pair == null) widget.onClose();
      });
      return;
    }
    for (final log in comparison.logs.values) {
      if (log.tail == null && !log.readFailed) read(log);
    }
  }

  Future<void> read(ComparedLog log) async {
    if (log.reading || !log.current) return;
    log.reading = true;
    SessionReport? report;
    try {
      report = await sessionLog(preview: _preview, id: log.client.row.id);
    } on String {
      report = null;
    } finally {
      log.reading = false;
    }
    if (!mounted || comparison.logs[log.client] != log) return;
    if (log.accept(report)) setState(() {});
  }

  Widget source(GameSession client, GameSession other, bool left) {
    final name = Tooltip(
      message: client.title,
      child: Text(
        client.title,
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
        style: AppTextStyle.subheadline.of(context, emphasized: true),
      ),
    );
    final clients = widget.clients;
    if (clients.length == 2) return name;
    final pair = comparison.pair;
    return PopupAnchor(
      bare: true,
      placement: PopupPlacement.overAnchorStart,
      targetBuilder: (open) => Semantics(
        hint: t.common.switchClient,
        child: PressSurface(
          fill: Colors.transparent,
          shape: AppShape.sm,
          onPressed: open,
          child: Row(
            spacing: 4,
            children: [
              Flexible(child: name),
              const GlyphIcon(Glyphs.chevronDown, size: 16),
            ],
          ),
        ),
      ),
      popupBuilder: (_) => PopupMenu(
        items: [
          for (final candidate in clients)
            if (candidate != other)
              PopupMenuItem(
                label: candidate.title,
                subtitle: candidate.indicator,
                checked: candidate == client,
                onPressed: () {
                  if (!mounted ||
                      comparison.pair != pair ||
                      !widget.clients.contains(candidate) ||
                      candidate == client) {
                    return;
                  }
                  setState(() {
                    comparison.pair = left
                        ? (candidate, other)
                        : (other, candidate);
                    sync();
                  });
                },
              ),
        ],
      ),
    );
  }

  Widget problem(GameSession client, String message) {
    final log = comparison.logs[client];
    final tail = log?.tail;
    final line = tail?.error;
    final label = t.compare.clientMessage(
      client: client.title,
      message: message,
    );
    final (left, right) = comparison.pair!;
    final hidden = client != left && client != right;
    final jump = line == null ? null : t.compare.lineNumber(line: line + 1);
    final colors = context.colorScheme;
    return Semantics(
      liveRegion: true,
      hint: jump == null ? null : t.compare.jumpToError,
      child: Tooltip(
        message: label,
        child: PressSurface(
          fill: colors.errorContainer,
          shape: AppShape.sm,
          foreground: colors.onErrorContainer,
          padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4),
          onPressed: !hidden && line == null
              ? null
              : () {
                  if (comparison.logs[client]?.tail != tail) return;
                  setState(() {
                    if (hidden) {
                      comparison.pair = (left, client);
                      sync();
                    }
                    if (line != null) log!.seek(line);
                  });
                },
          child: DefaultTextStyle(
            style: context.listCaptionStyle.copyWith(
              color: colors.onErrorContainer,
            ),
            child: Row(
              spacing: 8,
              children: [
                Expanded(
                  child: Text(
                    label,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                  ),
                ),
                if (jump != null) Text(jump),
                if (hidden || jump != null)
                  const GlyphIcon(Glyphs.chevronForward, size: 14),
              ],
            ),
          ),
        ),
      ),
    );
  }

  Widget lines(ComparedLog log, LogTail tail) {
    final colors = context.colorScheme;
    final pivot = tail.origin ?? tail.lines.length;
    const center = ValueKey('compare-origin');
    Widget row(int index) {
      final error = index == tail.error;
      return Container(
        color: error ? colors.errorContainer : null,
        padding: const EdgeInsets.symmetric(horizontal: 6),
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          spacing: 8,
          children: [
            SelectionContainer.disabled(
              child: Text(
                tail.number(index),
                style: TextStyle(
                  color: error
                      ? colors.onErrorContainer
                      : colors.onSurfaceVariant,
                ),
              ),
            ),
            Expanded(
              child: Text(
                tail.lines[index],
                style: error ? TextStyle(color: colors.onErrorContainer) : null,
              ),
            ),
          ],
        ),
      );
    }

    // Anchor by line, not pixel height: each side wraps independently.
    return NotificationListener<ScrollUpdateNotification>(
      onNotification: (event) {
        final following = event.metrics.extentAfter == 0;
        if (following != log.following) {
          setState(() => log.following = following);
        }
        return false;
      },
      child: SelectionArea(
        key: ValueKey((log, log.view, tail.origin)),
        child: DefaultTextStyle.merge(
          style: const TextStyle(
            fontFamily: 'monospace',
            fontSize: 12,
            height: 1.5,
          ),
          child: CustomScrollView(
            primary: false,
            center: center,
            anchor: tail.origin == null
                ? 1
                : clampDouble(pivot / tail.lines.length, 0, .75),
            slivers: [
              SliverList.builder(
                itemCount: pivot,
                itemBuilder: (_, i) => row(pivot - i - 1),
              ),
              SliverList.builder(
                key: center,
                itemCount: tail.lines.length - pivot,
                itemBuilder: (_, i) => row(pivot + i),
              ),
            ],
          ),
        ),
      ),
    );
  }

  Widget body(GameSession client, ComparedLog? log) {
    final tail = log?.tail;
    if (log != null && tail != null && tail.lines.isNotEmpty) {
      return lines(log, tail);
    }
    final status = switch (log) {
      null => client.clientStatus,
      ComparedLog(readFailed: true) => t.common.logReadFailed,
      ComparedLog(tail: null) => t.compare.loadingLogProgress,
      ComparedLog(failure: null) => t.common.noSessionLogYet,
      _ => t.compare.noSessionLog,
    };
    return Center(
      child: Semantics(
        liveRegion: true,
        child: Text(status, style: context.listSubtitleStyle),
      ),
    );
  }

  Widget pane(
    GameSession client,
    GameSession other,
    bool close,
    double headerHeight,
  ) {
    final log = comparison.logs[client];
    return Expanded(
      key: ObjectKey(client),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          SizedBox(
            height: headerHeight,
            child: Row(
              children: [
                Expanded(
                  child: source(client, other, comparison.pair!.$1 == client),
                ),
                if (log != null && (!log.following || log.readFailed))
                  TextButton(
                    onPressed: () {
                      setState(() => log.seek(null));
                      if (log.failure == null || log.readFailed) read(log);
                    },
                    child: Text(
                      log.readFailed ? t.compare.retryLog : t.compare.latest,
                    ),
                  ),
                if (close)
                  IconButton(
                    tooltip: t.compare.closeComparison,
                    icon: const GlyphIcon(Glyphs.close, size: 18),
                    onPressed: widget.onClose,
                  ),
              ],
            ),
          ),
          Expanded(child: body(client, log)),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final pair = comparison.pair;
    if (pair == null) return const SizedBox.shrink();
    final (left, right) = pair;
    final problems = [
      for (final client in widget.clients)
        if (compareFailure(client, comparison.logs[client]?.tail)
            case final message?)
          problem(client, message),
    ];
    return LayoutBuilder(
      builder: (context, constraints) {
        final stacked = constraints.maxWidth < 640;
        final header = clampDouble(
          (constraints.maxHeight - _clientGap) / (stacked ? 4 : 2),
          0,
          40,
        );
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (problems.isNotEmpty)
              ConstrainedBox(
                constraints: BoxConstraints(
                  maxHeight: constraints.maxHeight * .25,
                ),
                child: SingleChildScrollView(
                  primary: false,
                  child: Column(spacing: 2, children: problems),
                ),
              ),
            Expanded(
              child: Flex(
                direction: stacked ? Axis.vertical : Axis.horizontal,
                crossAxisAlignment: CrossAxisAlignment.stretch,
                spacing: _clientGap,
                children: [
                  pane(left, right, stacked, header),
                  pane(right, left, !stacked, header),
                ],
              ),
            ),
          ],
        );
      },
    );
  }
}
