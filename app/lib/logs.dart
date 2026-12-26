part of 'main.dart';

class _LogTail {
  _LogTail(SessionReport report)
    : lines = report.text.isEmpty ? const [] : report.text.split('\n'),
      advice = report.advice {
    final index = report.culprit;
    culprit = index >= 0 && index < lines.length ? index : null;
  }

  final List<String> lines;
  final String advice;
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
    const SessionReport(text: 'start\n\n异常', culprit: 2, advice: 'Check Java'),
  );
  final text = tail.exportText();
  assert(text.contains(tr('line 3 of this excerpt', '本节选第 3 行')));
  assert(
    text.contains('Check Java') && text.endsWith('1  start\n2  \n3  异常\n'),
  );
  final first = _LogTail(
    const SessionReport(text: 'failure', culprit: 0, advice: ''),
  );
  assert(
    first.culprit == 0 &&
        first.exportText().contains(tr('line 1 of this excerpt', '本节选第 1 行')),
  );
  final clean = _LogTail(
    const SessionReport(text: 'running', culprit: -1, advice: ''),
  );
  assert(
    clean.culprit == null && !clean.exportText().contains(tr('Error:', '错误：')),
  );
  return true;
}

class _Logs extends StatefulWidget {
  const _Logs({super.key, required this.id, this.failed = false});

  final String id;
  final bool failed;

  @override
  State<_Logs> createState() => _LogsState();
}

class _LogsState extends State<_Logs> {
  final scroll = ScrollController(keepScrollOffset: false);
  late Future<_LogTail> log = readLog();
  bool saving = false, saveFailed = false;

  @override
  void initState() {
    super.initState();
    assert(_testLogTail());
  }

  @override
  void didUpdateWidget(_Logs oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.id != widget.id || oldWidget.failed != widget.failed) {
      refresh();
    }
  }

  @override
  void dispose() {
    scroll.dispose();
    super.dispose();
  }

  Future<_LogTail> readLog() async =>
      _LogTail(await sessionLog(preview: _preview, id: widget.id));

  void refresh() {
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

  Widget contents(_LogTail tail) {
    final colors = context.colorScheme;
    final lines = tail.lines;
    final pivot = tail.culprit ?? lines.length;
    const center = ValueKey('log-origin');
    Widget row(int index) {
      final error = index == tail.culprit;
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
      key: ObjectKey(tail),
      child: DefaultTextStyle.merge(
        style: const TextStyle(
          fontFamily: 'monospace',
          fontSize: 12,
          height: 1.5,
        ),
        child: CustomScrollView(
          controller: scroll,
          center: center,
          anchor: tail.culprit == null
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
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Wrap(
            alignment: WrapAlignment.end,
            children: [
              if (tail?.culprit case final index?)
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
          if (tail != null && tail.advice.isNotEmpty)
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
