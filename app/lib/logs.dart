part of 'main.dart';

final _consoleStyle = TextStyle(
  fontFamily: Platform.isMacOS
      ? 'SF Mono'
      : Platform.isWindows
      ? 'Consolas'
      : 'monospace',
  fontFamilyFallback: [
    if (Platform.isMacOS) 'Menlo',
    'Cascadia Mono',
    'DejaVu Sans Mono',
    'Liberation Mono',
    'monospace',
  ],
  fontSize: 12,
  height: 1.5,
);

class LogTail {
  LogTail(this.report, {bool live = false})
    : lines = report.text.isEmpty ? const [] : report.text.split('\n') {
    final index = report.culprit;
    culprit = index >= 0 && index < lines.length ? index : null;
    if (!live) origin = error;
  }

  final SessionReport report;
  final List<String> lines;
  String get advice => switch (report.diagnosticCode) {
    'disk_full' => t.diagnostics.diskFull,
    'java_incompatible' => t.diagnostics.javaIncompatible,
    'memory_reservation' => t.diagnostics.memoryReservation,
    'out_of_memory' => t.diagnostics.outOfMemory,
    'shutdown_stall' => t.diagnostics.shutdownStall,
    'graphics' => t.diagnostics.graphics,
    'mixin' => t.diagnostics.mixin,
    'mod_conflict' => t.diagnostics.modConflict,
    'mod_load' => t.diagnostics.modLoad,
    _ => report.advice,
  };
  List<DependencyIssue> get issues => report.issues;
  late final int? culprit;
  late final int digits = lines.length.toString().length;
  int issueIndex = 0;
  int? origin;

  DependencyIssue? get issue => issues.isEmpty ? null : issues[issueIndex];
  int? get error => issue?.line ?? culprit;

  void nextIssue() {
    issueIndex = (issueIndex + 1) % issues.length;
    origin = error;
  }

  LogTail advance(SessionReport next, {required bool atBottom}) {
    // The excerpt can lose lines at the front. Keep the exact snapshot being read.
    if (!atBottom ||
        (report.text == next.text &&
            report.culprit == next.culprit &&
            report.advice == next.advice &&
            report.diagnosticCode == next.diagnosticCode &&
            listEquals(issues, next.issues))) {
      return this;
    }
    final updated = LogTail(next, live: true);
    if (issueIndex < updated.issues.length) updated.issueIndex = issueIndex;
    return updated;
  }

  String number(int index) => (index + 1).toString().padLeft(digits);

  String exportText() {
    final out = StringBuffer(t.logs.excerptTitle)..writeln();
    if (culprit case final index?) {
      final line = index + 1;
      out.writeln(t.logs.excerptError(line: line));
    }
    if (advice.isNotEmpty) out.writeln(t.logs.advice(advice: advice));
    out.writeln();
    for (var i = 0; i < lines.length; i++) {
      out.writeln('${number(i)}  ${lines[i]}');
    }
    return out.toString();
  }
}

class _Logs extends StatefulWidget {
  const _Logs({
    super.key,
    required this.row,
    required this.locked,
    required this.submit,
    this.live = false,
  });

  final Instance row;
  final bool locked;
  final bool live;
  final void Function(ModInstall, Rect) submit;

  @override
  State<_Logs> createState() => _LogsState();
}

class _LogsState extends State<_Logs> {
  final scroll = ScrollController(keepScrollOffset: false);
  LogTail? log;
  Timer? timer;
  int revision = 0;
  bool reading = false, readFailed = false;
  bool saving = false, saveFailed = false;
  bool reviewing = false;

  bool get atBottom => !scroll.hasClients || scroll.position.extentAfter == 0;

  @override
  void initState() {
    super.initState();
    refresh();
  }

  @override
  void didUpdateWidget(_Logs oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.row.id != oldWidget.row.id ||
        widget.live != oldWidget.live ||
        (!widget.live && oldWidget.locked && !widget.locked)) {
      refresh();
    }
  }

  @override
  void dispose() {
    timer?.cancel();
    scroll.dispose();
    super.dispose();
  }

  void refresh() {
    revision++;
    timer?.cancel();
    log = null;
    readFailed = saveFailed = false;
    if (!reading) readLog();
  }

  void schedulePoll() {
    timer = Timer(const Duration(seconds: 1), () {
      if (atBottom) {
        readLog();
      } else {
        schedulePoll();
      }
    });
  }

  Future<void> readLog() async {
    assert(!reading);
    reading = true;
    final current = revision;
    final origin = log?.origin;
    SessionReport? report;
    try {
      report = await sessionLog(preview: _preview, id: widget.row.id);
    } catch (_) {
      report = null;
    }
    reading = false;
    if (!mounted) return;
    // A refresh during a read supersedes its result but waits for it to finish.
    if (current != revision) {
      readLog();
      return;
    }
    if (widget.live) schedulePoll();
    if (report == null) {
      if (!readFailed) setState(() => readFailed = true);
      return;
    }
    final next =
        log?.advance(report, atBottom: origin == log?.origin && atBottom) ??
        LogTail(report, live: widget.live);
    if (next == log && !readFailed) return;
    setState(() {
      log = next;
      readFailed = false;
    });
  }

  Future<void> save(LogTail tail) async {
    final current = revision;
    setState(() {
      saving = true;
      saveFailed = false;
    });
    try {
      final location = await getSaveLocation(
        suggestedName: 'dimensions-log.txt',
        acceptedTypeGroups: [
          XTypeGroup(label: t.logs.text, extensions: const ['txt']),
        ],
      );
      if (location != null) {
        await pendingWrites.run(
          () => File(location.path).writeAsString(tail.exportText()),
        );
      }
    } catch (_) {
      if (mounted && current == revision) saveFailed = true;
    } finally {
      if (mounted) setState(() => saving = false);
    }
  }

  Future<void> repair(DependencyIssue issue) async {
    if (reviewing || widget.locked || issue.repair == null) return;
    final row = widget.row;
    reviewing = true;
    try {
      await showAppDialog<bool>(
        context: context,
        dismissible: false,
        child: Center(
          child: Padding(
            padding: const EdgeInsets.all(20),
            child: ConstrainedBox(
              constraints: const BoxConstraints.tightFor(width: 560)
                  .copyWith(maxHeight: 440),
              child: Card(
                inert: true,
                padding: const EdgeInsets.all(18),
                child: ModsPanel(
                  submit: widget.submit,
                  instance: row,
                  preview: _preview,
                  locked: false,
                  issue: issue,
                ),
              ),
            ),
          ),
        ),
      );
    } finally {
      reviewing = false;
    }
  }

  Widget issueSummary(LogTail tail, DependencyIssue issue) {
    final count = tail.issues.length;
    final label = switch ((issue.enabled, issue.installed)) {
      (final String version, _) => t.logs.enabledVersion(version: version),
      (_, final String version) => t.logs.reportedVersion(version: version),
      _ => t.logs.missing,
    };
    final description =
        '${issue.parent} → ${issue.target} ${issue.constraint}\n$label';
    return Padding(
      padding: const EdgeInsets.only(bottom: 8),
      child: Row(
        spacing: 6,
        children: [
          Expanded(
            child: Tooltip(
              message: description,
              child: Text(
                description,
                style: context.listSubtitleStyle,
                maxLines: 3,
                overflow: TextOverflow.ellipsis,
              ),
            ),
          ),
          if (count > 1)
            TextButton(
              onPressed: () => setState(tail.nextIssue),
              child: Text(
                t.logs.nextIssue(index: tail.issueIndex + 1, count: count),
              ),
            ),
          if (issue.repair != null && widget.row.supportsFabricRepair)
            FilledButton(
              key: ValueKey(widget.locked),
              onPressed: widget.locked ? null : () => repair(issue),
              child: Text(
                issue.installed == null
                    ? t.logs.findOnModrinth
                    : t.logs.findUpdate,
              ),
            ),
        ],
      ),
    );
  }

  Widget contents(LogTail tail) {
    final colors = context.colorScheme;
    final lines = tail.lines;
    final culprit = tail.error;
    final pivot = tail.origin ?? lines.length;
    const center = ValueKey('log-origin');
    Widget row(int index) {
      final error = index == culprit;
      final line = index + 1;
      return Container(
        color: error ? colors.errorContainer : null,
        padding: const EdgeInsets.only(left: 6, right: 14),
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          spacing: 10,
          children: [
            SelectionContainer.disabled(
              child: Text(
                tail.number(index),
                semanticsLabel: error ? t.logs.errorOnLine(line: line) : null,
                style: TextStyle(
                  color: error
                      ? colors.onErrorContainer
                      : colors.onSurfaceVariant,
                  fontWeight: error ? FontWeight.bold : null,
                ),
              ),
            ),
            Expanded(
              child: Text(
                lines[index],
                style: error ? TextStyle(color: colors.onErrorContainer) : null,
              ),
            ),
          ],
        ),
      );
    }

    // Offset zero stays at the error (or the end), even when long lines wrap.
    return SelectionArea(
      key: ValueKey((revision, tail.origin)),
      child: DefaultTextStyle.merge(
        style: _consoleStyle,
        child: CustomScrollView(
          controller: scroll,
          center: center,
          anchor: tail.origin == null
              ? 1
              : clampDouble(pivot / lines.length, 0, .75),
          slivers: [
            SliverList.builder(
              itemCount: pivot,
              itemBuilder: (_, i) => row(pivot - i - 1),
            ),
            SliverList.builder(
              key: center,
              itemCount: lines.length - pivot,
              itemBuilder: (_, i) => row(pivot + i),
            ),
          ],
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final tail = log;
    if (tail == null && !readFailed) {
      return Center(
        child: AppActivity(size: 22, semanticLabel: t.logs.loadingLog),
      );
    }
    final hasLines = tail != null && tail.lines.isNotEmpty;
    final issue = tail?.issue;
    String readError() => t.common.logReadFailed;
    Widget warning(String message) => Semantics(
      liveRegion: true,
      child: Text(message, style: TextStyle(color: context.colorScheme.error)),
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Wrap(
          alignment: WrapAlignment.end,
          children: [
            if (tail case LogTail(error: final index?))
              TextButton(
                onPressed: () {
                  if (tail.origin == index) {
                    scroll.jumpTo(0);
                  } else {
                    setState(() => tail.origin = index);
                  }
                },
                child: Text(t.common.goToLine(line: index + 1)),
              ),
            TextButton(
              onPressed: () => setState(refresh),
              child: Text(t.common.refresh),
            ),
            if (hasLines)
              TextButton(
                key: ValueKey(saving),
                onPressed: saving ? null : () => save(tail),
                child: Text(t.logs.exportLog),
              ),
          ],
        ),
        if (readFailed && hasLines) warning(readError()),
        if (saveFailed) warning(t.logs.logSaveFailed),
        if (issue != null)
          issueSummary(tail!, issue)
        else if (tail != null && tail.advice.isNotEmpty)
          Padding(
            padding: const EdgeInsets.only(bottom: 8),
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxHeight: 72),
              child: SingleChildScrollView(
                child: Semantics(
                  liveRegion: true,
                  child: Text(tail.advice, style: context.listSubtitleStyle),
                ),
              ),
            ),
          ),
        Expanded(
          child: hasLines
              ? contents(tail)
              : readFailed
              ? Center(
                  child: Semantics(liveRegion: true, child: Text(readError())),
                )
              : EmptyState(t.common.noSessionLogYet, icon: Tabler.terminal),
        ),
      ],
    );
  }
}
