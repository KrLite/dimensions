part of 'main.dart';

class _LogTail {
  _LogTail(this.report, {bool live = false})
    : lines = report.text.isEmpty ? const [] : report.text.split('\n') {
    final index = report.culprit;
    culprit = index >= 0 && index < lines.length ? index : null;
    if (!live) origin = error;
  }

  final SessionReport report;
  final List<String> lines;
  String get advice => report.advice;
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

  _LogTail advance(SessionReport next, {required bool atBottom}) {
    // The excerpt can lose lines at the front. Keep the exact snapshot being read.
    if (!atBottom ||
        (report.text == next.text &&
            report.culprit == next.culprit &&
            advice == next.advice &&
            listEquals(issues, next.issues))) {
      return this;
    }
    final updated = _LogTail(next, live: true);
    if (issueIndex < updated.issues.length) updated.issueIndex = issueIndex;
    return updated;
  }

  String number(int index) => (index + 1).toString().padLeft(digits);

  String exportText() {
    final out = StringBuffer(
      tr('Dimensions session log (excerpt)', 'Dimensions 运行日志（节选）'),
    )..writeln();
    if (culprit case final index?) {
      final line = index + 1;
      out.writeln(tr('Error: line $line of this excerpt', '错误：本节选第 $line 行'));
    }
    if (advice.isNotEmpty) out.writeln(tr('Advice: $advice', '建议：$advice'));
    out.writeln();
    for (var i = 0; i < lines.length; i++) {
      out.writeln('${number(i)}  ${lines[i]}');
    }
    return out.toString();
  }
}

bool _testLogTail() {
  final tail = _LogTail(
    const SessionReport(
      text: 'start\n\n异常',
      culprit: 2,
      advice: 'Check Java',
      issues: [],
    ),
  );
  final text = tail.exportText();
  assert(text.contains(tr('line 3 of this excerpt', '本节选第 3 行')));
  assert(
    text.contains('Check Java') && text.endsWith('1  start\n2  \n3  异常\n'),
  );
  final first = _LogTail(
    const SessionReport(text: 'failure', culprit: 0, advice: '', issues: []),
  );
  assert(
    first.culprit == 0 &&
        first.exportText().contains(tr('line 1 of this excerpt', '本节选第 1 行')),
  );
  final clean = _LogTail(
    const SessionReport(text: 'running', culprit: -1, advice: '', issues: []),
  );
  assert(
    clean.culprit == null && !clean.exportText().contains(tr('Error:', '错误：')),
  );
  const failure = SessionReport(
    text: 'running\nfailure',
    culprit: 1,
    advice: '',
    issues: [],
  );
  assert(identical(clean.advance(failure, atBottom: false), clean));
  final live = clean.advance(failure, atBottom: true);
  assert(
    live.lines.last == 'failure' && live.error == 1 && live.origin == null,
  );
  live.origin = live.error;
  final unchanged = SessionReport(
    text: failure.text,
    culprit: 1,
    advice: '',
    issues: [],
  );
  assert(identical(live.advance(unchanged, atBottom: true), live));
  final revised = live.advance(
    SessionReport(text: failure.text, culprit: 0, advice: '', issues: []),
    atBottom: true,
  );
  assert(revised.error == 0 && revised.origin == null && first.origin == 0);
  return true;
}

class _Logs extends StatefulWidget {
  const _Logs({
    super.key,
    required this.row,
    required this.locked,
    required this.onRepaired,
    this.live = false,
  });

  final Instance row;
  final bool locked;
  final bool live;
  final ValueChanged<String> onRepaired;

  @override
  State<_Logs> createState() => _LogsState();
}

class _LogsState extends State<_Logs> {
  final scroll = ScrollController(keepScrollOffset: false);
  _LogTail? log;
  Timer? timer;
  int revision = 0;
  bool reading = false, readFailed = false;
  bool saving = false, saveFailed = false;
  bool reviewing = false;

  bool get atBottom => !scroll.hasClients || scroll.position.extentAfter == 0;

  @override
  void initState() {
    super.initState();
    assert(_testLogTail());
    refresh();
  }

  @override
  void didUpdateWidget(_Logs oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.row.id != oldWidget.row.id || widget.live != oldWidget.live) {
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
        _LogTail(report, live: widget.live);
    if (next == log && !readFailed) return;
    setState(() {
      log = next;
      readFailed = false;
    });
  }

  Future<void> save(_LogTail tail) async {
    final current = revision;
    setState(() {
      saving = true;
      saveFailed = false;
    });
    try {
      final location = await getSaveLocation(
        suggestedName: 'dimensions-log.txt',
        acceptedTypeGroups: [
          XTypeGroup(label: tr('Text', '文本'), extensions: const ['txt']),
        ],
      );
      if (location != null) {
        await File(location.path).writeAsString(tail.exportText());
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
      final result = await showFloatingDialog<bool>(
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
      if (result == true && mounted && widget.row.id == row.id) {
        setState(refresh);
        widget.onRepaired(row.id);
      }
    } finally {
      reviewing = false;
    }
  }

  Widget issueSummary(_LogTail tail, DependencyIssue issue) {
    final count = tail.issues.length;
    final label = switch ((issue.enabled, issue.installed)) {
      (final String version, _) => tr('Enabled: $version', '已启用：$version'),
      (_, final String version) => tr('Reported: $version', '日志版本：$version'),
      _ => tr('Missing', '缺失'),
    };
    final description =
        '${issue.parent} → ${issue.target}\n${issue.constraint} · $label';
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
                tr(
                  'Next ${tail.issueIndex + 1}/$count',
                  '下一项 ${tail.issueIndex + 1}/$count',
                ),
              ),
            ),
          if (issue.repair != null && widget.row.supportsFabricRepair)
            FilledButton(
              key: ValueKey(widget.locked),
              onPressed: widget.locked ? null : () => repair(issue),
              child: Text(
                issue.installed == null
                    ? tr('Find on Modrinth', '查找依赖')
                    : tr('Find Update', '查找替代版本'),
              ),
            ),
        ],
      ),
    );
  }

  Widget contents(_LogTail tail) {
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
                semanticsLabel: error
                    ? tr('Error on line $line', '第 $line 行出错')
                    : null,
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
        style: const TextStyle(
          fontFamily: 'monospace',
          fontSize: 12,
          height: 1.5,
        ),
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
        child: ActivityIndicator(
          size: 22,
          semanticLabel: tr('Loading log', '正在读取日志'),
        ),
      );
    }
    final hasLines = tail != null && tail.lines.isNotEmpty;
    final issue = tail?.issue;
    String readError() => tr('Could not read the log.', '无法读取日志。');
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
            if (tail case _LogTail(error: final index?))
              TextButton(
                onPressed: () {
                  if (tail.origin == index) {
                    scroll.jumpTo(0);
                  } else {
                    setState(() => tail.origin = index);
                  }
                },
                child: Text(
                  tr('Jump to error · ${index + 1}', '跳至错误 · 第 ${index + 1} 行'),
                ),
              ),
            TextButton(
              onPressed: () => setState(refresh),
              child: Text(tr('Refresh', '刷新')),
            ),
            if (hasLines)
              TextButton(
                key: ValueKey(saving),
                onPressed: saving ? null : () => save(tail),
                child: Text(tr('Export…', '导出…')),
              ),
          ],
        ),
        if (readFailed && hasLines) warning(readError()),
        if (saveFailed) warning(tr('Could not save the log.', '无法保存日志。')),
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
              : Center(
                  child: Semantics(
                    liveRegion: true,
                    child: Text(
                      readFailed
                          ? readError()
                          : tr('No session log yet', '还没有运行日志'),
                    ),
                  ),
                ),
        ),
      ],
    );
  }
}
