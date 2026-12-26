part of 'main.dart';

class _LogTail {
  _LogTail(SessionReport report)
    : lines = report.text.isEmpty ? const [] : report.text.split('\n'),
      issues = report.issues,
      advice = report.advice {
    final index = report.culprit;
    culprit = index >= 0 && index < lines.length ? index : null;
  }

  final List<String> lines;
  final String advice;
  final List<DependencyIssue> issues;
  late final int? culprit;
  late final int digits = lines.length.toString().length;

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
  return true;
}

class _Logs extends StatefulWidget {
  const _Logs({
    super.key,
    required this.row,
    required this.locked,
    required this.onRepaired,
  });

  final Instance row;
  final bool locked;
  final ValueChanged<String> onRepaired;

  @override
  State<_Logs> createState() => _LogsState();
}

class _LogsState extends State<_Logs> {
  final scroll = ScrollController(keepScrollOffset: false);
  late Future<_LogTail> log = readLog();
  bool saving = false, saveFailed = false;
  int issueIndex = 0;
  bool reviewing = false;

  @override
  void initState() {
    super.initState();
    assert(_testLogTail());
  }

  @override
  void dispose() {
    scroll.dispose();
    super.dispose();
  }

  Future<_LogTail> readLog() async =>
      _LogTail(await sessionLog(preview: _preview, id: widget.row.id));

  void refresh() {
    issueIndex = 0;
    saveFailed = false;
    log = readLog();
  }

  Future<void> save(_LogTail tail) async {
    final current = log;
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
      if (mounted && current == log) saveFailed = true;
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
      if (result == true && mounted) {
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
              onPressed: () =>
                  setState(() => issueIndex = (issueIndex + 1) % count),
              child: Text(
                tr(
                  'Next ${issueIndex + 1}/$count',
                  '下一项 ${issueIndex + 1}/$count',
                ),
              ),
            ),
          if (issue.repair != null && widget.row.fabric)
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

  Widget contents(_LogTail tail, int? culprit) {
    final colors = context.colorScheme;
    final lines = tail.lines;
    final pivot = culprit ?? lines.length;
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
      key: ValueKey((tail, culprit)),
      child: DefaultTextStyle.merge(
        style: const TextStyle(
          fontFamily: 'monospace',
          fontSize: 12,
          height: 1.5,
        ),
        child: CustomScrollView(
          controller: scroll,
          center: center,
          anchor: culprit == null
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
  Widget build(BuildContext context) => FutureBuilder<_LogTail>(
    future: log,
    builder: (context, snapshot) {
      if (snapshot.connectionState != ConnectionState.done) {
        return Center(
          child: ActivityIndicator(
            size: 22,
            semanticLabel: tr('Loading log', '正在读取日志'),
          ),
        );
      }
      final tail = snapshot.data;
      final hasLines = tail != null && tail.lines.isNotEmpty;
      final issue = tail != null && tail.issues.isNotEmpty
          ? tail.issues[issueIndex]
          : null;
      final culprit = issue?.line ?? tail?.culprit;
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Wrap(
            alignment: WrapAlignment.end,
            children: [
              if (culprit case final index?)
                TextButton(
                  onPressed: () => scroll.jumpTo(0),
                  child: Text(
                    tr(
                      'Jump to error · ${index + 1}',
                      '跳至错误 · 第 ${index + 1} 行',
                    ),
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
          if (saveFailed)
            Semantics(
              liveRegion: true,
              child: Text(
                tr('Could not save the log.', '无法保存日志。'),
                style: TextStyle(color: context.colorScheme.error),
              ),
            ),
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
                ? contents(tail, culprit)
                : Center(
                    child: Semantics(
                      liveRegion: true,
                      child: Text(
                        snapshot.hasError
                            ? tr('Could not read the log.', '无法读取日志。')
                            : tr('No session log yet', '还没有运行日志'),
                      ),
                    ),
                  ),
          ),
        ],
      );
    },
  );
}
