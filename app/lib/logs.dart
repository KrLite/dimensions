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

// Match the record header, not words such as "error" in a normal message.
final _logTime = RegExp(
  r'^\s*\[?(?:\d{4}-\d\d-\d\d[T ])?\d\d?:\d\d:\d\d(?:[.,]\d+)?'
  r'(?:Z|[+-]\d\d:?\d\d)?\]?',
);
final _logLevel = RegExp(
  r'\s*(?:\[[^\]]+\]\s+)??(?:\[[^\]]*/|\[)?'
  r'(FATAL|SEVERE|ERROR|FAILURE|BUILD FAILED|WARN(?:ING)?|INFO|DEBUG|TRACE)\b',
  caseSensitive: false,
);
final _logException = RegExp(
  r'\s*(Caused by:|Exception in thread|[\w.$]*(?:Exception|Error)\b)',
);

class LogLine {
  LogLine(this.text);

  final String text;
  late final int _timeEnd = _logTime.matchAsPrefix(text)?.end ?? 0;
  late final Match? _level =
      _logLevel.matchAsPrefix(text, _timeEnd) ??
      _logException.matchAsPrefix(text, _timeEnd);

  String get severity => switch (_level?.group(1)?.toUpperCase()) {
    null => '',
    'WARN' || 'WARNING' => 'WARN',
    'INFO' => 'INFO',
    'DEBUG' => 'DEBUG',
    'TRACE' => 'TRACE',
    _ => 'ERROR',
  };

  TextSpan span(ColorScheme colors, {LogSearch? search, int? active}) {
    final level = _level;
    if (level == null && _timeEnd == 0 && search == null) {
      return TextSpan(text: text);
    }
    final dark = colors.brightness == Brightness.dark;
    final muted = TextStyle(color: colors.onSurfaceVariant);
    final start = level == null ? text.length : level.end - level[1]!.length;
    final parts = <TextSpan>[];
    var offset = 0;
    void emit(int end, [TextStyle? style]) {
      if (end <= offset) return;
      parts.add(TextSpan(text: text.substring(offset, end), style: style));
      offset = end;
    }

    // Search ink takes precedence, even across a timestamp or level boundary.
    void plain(int end) {
      if (offset < _timeEnd) emit(math.min(end, _timeEnd), muted);
      if (offset < start) emit(math.min(end, start));
      if (level != null && offset < level.end && offset < end) {
        final color = switch (severity) {
          'ERROR' => colors.error,
          'WARN' => Color(dark ? 0xffffc275 : 0xff925000),
          'INFO' => Color(dark ? 0xff80dace : 0xff00685e),
          _ => colors.onSurfaceVariant,
        };
        emit(
          math.min(end, level.end),
          TextStyle(color: color, fontWeight: FontWeight.w600),
        );
      }
      emit(end);
    }

    if (search != null) {
      for (final hit in search.pattern.allMatches(text)) {
        plain(hit.start);
        final current = hit.start == active;
        emit(
          hit.end,
          TextStyle(
            backgroundColor: current ? colors.primary : colors.primaryContainer,
            color: current ? colors.onPrimary : colors.onPrimaryContainer,
          ),
        );
      }
    }
    plain(text.length);
    return TextSpan(children: parts);
  }
}

String _severity(String line) => LogLine(line).severity;

Widget _logText(BuildContext context, String line, {int? maxLines}) =>
    Text.rich(
      LogLine(line).span(context.colorScheme),
      style: _consoleStyle,
      maxLines: maxLines,
      overflow: maxLines == null ? TextOverflow.clip : TextOverflow.ellipsis,
    );

class LogSearch {
  LogSearch(List<String> lines, String query)
    : assert(query.isNotEmpty),
      pattern = RegExp(
        RegExp.escape(query),
        caseSensitive: false,
        unicode: true,
      ) {
    for (var i = 0; i < lines.length; i++) {
      for (final hit in pattern.allMatches(lines[i])) {
        _hits.add((line: i, start: hit.start));
      }
    }
  }

  final RegExp pattern;
  final _hits = <({int line, int start})>[];
  int _index = 0;
  int get count => _hits.length;
  int get number => count == 0 ? 0 : _index + 1;
  ({int line, int start})? get current => count == 0 ? null : _hits[_index];

  void move(int delta) {
    if (count != 0) _index = (_index + delta) % count;
  }
}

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

  String exportText({bool complete = false}) {
    final out = StringBuffer(complete ? t.library.logs : t.logs.excerptTitle)
      ..writeln();
    if (culprit case final index?) {
      final line = index + 1;
      out.writeln(
        complete
            ? t.logs.errorOnLine(line: line)
            : t.logs.excerptError(line: line),
      );
    }
    if (advice.isNotEmpty) out.writeln(t.logs.advice(advice: advice));
    out.writeln();
    for (var i = 0; i < lines.length; i++) {
      out.writeln('${number(i)}  ${lines[i]}');
    }
    return out.toString();
  }
}

// Use a real line as the scroll origin. Pixel estimates drift on wrapped lines,
// especially when the work area is resized while inspecting a failure.
class LogConsole extends StatelessWidget {
  const LogConsole({
    super.key,
    required this.tail,
    required this.scroll,
    this.lineCount,
    this.search,
    this.onPause,
    this.activeLine,
  });

  final LogTail tail;
  final ScrollController scroll;
  final int? lineCount;
  final LogSearch? search;
  final VoidCallback? onPause;
  final GlobalKey? activeLine;

  @override
  Widget build(BuildContext context) {
    final colors = context.colorScheme;
    final count = lineCount ?? tail.lines.length;
    final pivot = tail.origin ?? count;
    final hit = search?.current;
    const center = ValueKey('log-origin');
    Widget row(int index) {
      final error = index == tail.error;
      final current = hit?.line == index;
      return Container(
        color: error ? colors.error.withValues(alpha: .10) : null,
        padding: const EdgeInsets.only(left: 8, right: 16),
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          spacing: 12,
          children: [
            SelectionContainer.disabled(
              child: Text(
                tail.number(index),
                semanticsLabel: error
                    ? t.logs.errorOnLine(line: index + 1)
                    : null,
                style: TextStyle(
                  color: error ? colors.error : colors.onSurfaceVariant,
                  fontWeight: error ? FontWeight.bold : null,
                ),
              ),
            ),
            Expanded(
              child: Text.rich(
                LogLine(tail.lines[index]).span(
                  colors,
                  search: search,
                  active: current ? hit!.start : null,
                ),
                key: current ? activeLine : null,
              ),
            ),
          ],
        ),
      );
    }

    // Prism normally accepts mouse drags on the scrollable itself. Keep the
    // thumb outside the selection region and let the text own those drags.
    return Scrollbar(
      controller: scroll,
      thumbVisibility: true,
      child: NotificationListener<ScrollUpdateNotification>(
        onNotification: (event) {
          if (event.metrics.extentAfter > 0) onPause?.call();
          return false;
        },
        child: SelectionArea(
          key: ValueKey(tail.origin),
          onSelectionChanged: onPause == null
              ? null
              : (selection) {
                  if (selection != null && selection.plainText.isNotEmpty) {
                    onPause!();
                  }
                },
          child: DefaultTextStyle(
            style: _consoleStyle.copyWith(color: colors.onSurface),
            child: CustomScrollView(
              controller: scroll,
              scrollBehavior: ScrollConfiguration.of(context).copyWith(
                dragDevices: const ScrollBehavior().dragDevices,
                scrollbars: false,
              ),
              center: center,
              anchor: tail.origin == null
                  ? 1
                  : clampDouble(pivot / count, 0, .35),
              slivers: [
                SliverList.builder(
                  itemCount: pivot,
                  itemBuilder: (_, i) => row(pivot - i - 1),
                ),
                SliverList.builder(
                  key: center,
                  itemCount: count - pivot,
                  itemBuilder: (_, i) => row(pivot + i),
                ),
              ],
            ),
          ),
        ),
      ),
    );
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
  final query = TextEditingController();
  final findFocus = FocusNode();
  final activeLine = GlobalKey();
  LogSearch? search;
  LogTail? log;
  Timer? timer;
  int revision = 0;
  bool reading = false, readFailed = false;
  bool saving = false, saveFailed = false;
  bool reviewing = false;
  bool paused = false;
  bool get following => widget.live && !paused;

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
    findFocus.dispose();
    query.dispose();
    scroll.dispose();
    super.dispose();
  }

  void refresh() {
    revision++;
    timer?.cancel();
    log = null;
    search = null;
    query.clear();
    paused = readFailed = saveFailed = false;
    if (!reading) readLog();
  }

  void pause() {
    if (!following) return;
    timer?.cancel();
    setState(() => paused = true);
  }

  void latest() {
    setState(() {
      search = null;
      query.clear();
      log!.origin = null;
      paused = false;
      // Discard the old selection even when it was on the very last line.
      revision++;
    });
    if (widget.live && !reading) readLog();
  }

  Future<void> readLog() async {
    assert(!reading);
    reading = true;
    final current = revision;
    SessionReport? report;
    try {
      report = await (widget.live ? sessionLog : completeSessionLog)(
        preview: _preview,
        id: widget.row.id,
      );
    } catch (_) {
      report = null;
    }
    reading = false;
    if (!mounted) return;
    if (paused) return;
    // A refresh during a read supersedes its result but waits for it to finish.
    if (current != revision) {
      readLog();
      return;
    }
    if (following) timer = Timer(const Duration(seconds: 1), readLog);
    if (report == null) {
      if (!readFailed) setState(() => readFailed = true);
      return;
    }
    final next =
        log?.advance(report, atBottom: !paused) ??
        LogTail(report, live: widget.live);
    if (next == log && !readFailed) return;
    setState(() {
      log = next;
      readFailed = false;
    });
  }

  void find() {
    findFocus.requestFocus();
    query.selection = TextSelection(
      baseOffset: 0,
      extentOffset: query.text.length,
    );
  }

  void locate(int index) {
    pause();
    if (log!.origin == index && scroll.hasClients) scroll.jumpTo(0);
    setState(() => log!.origin = index);
  }

  void filter(String text) {
    if (text.isNotEmpty) pause();
    setState(() {
      search = text.isEmpty ? null : LogSearch(log!.lines, text);
    });
    reveal();
  }

  void move(int delta) {
    search?.move(delta);
    reveal();
  }

  void page(int direction) {
    final position = scroll.position;
    scroll.jumpTo(
      clampDouble(
        position.pixels + direction * position.viewportDimension * .9,
        position.minScrollExtent,
        position.maxScrollExtent,
      ),
    );
  }

  void reveal() {
    final hit = search?.current;
    if (hit == null) return;
    locate(hit.line);
    // A single JVM argument list can wrap over several screens. Only measure
    // the active paragraph when anchoring its first row isn't enough.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      final target = activeLine.currentContext;
      if (target == null || hit != search?.current) return;
      final box = target.findRenderObject()! as RenderBox;
      final position = scroll.position;
      final height = position.viewportDimension;
      if (box.size.height <= height * .65) return;
      final painter = TextPainter(
        text: TextSpan(
          style: DefaultTextStyle.of(target).style,
          children: [(target.widget as Text).textSpan!],
        ),
        textDirection: Directionality.of(target),
        textScaler: MediaQuery.textScalerOf(target),
      )..layout(maxWidth: box.size.width);
      final caret = painter.getOffsetForCaret(
        TextPosition(offset: hit.start),
        Rect.zero,
      );
      painter.dispose();
      final viewport = position.context.storageContext.findRenderObject()!;
      final y = box.localToGlobal(caret, ancestor: viewport).dy;
      if (y > height * .7) {
        scroll.jumpTo(
          math.min(position.maxScrollExtent, scroll.offset + y - height * .35),
        );
      }
    });
  }

  Future<void> copy(LogTail tail) async {
    try {
      await Clipboard.setData(ClipboardData(text: tail.report.text));
      if (mounted) BannerHost.maybeOf(context)?.show(t.logs.copied);
    } on PlatformException {
      if (mounted) {
        BannerHost.maybeOf(context)
            ?.show(t.logs.copyFailed, level: BannerLevel.error);
      }
    }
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
          () =>
              File(location.path)
                  .writeAsString(tail.exportText(complete: !widget.live)),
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
    final repairable = issue.repair != null && widget.row.supportsFabricRepair;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(description, style: context.listSubtitleStyle),
        if (count > 1 || repairable)
          Wrap(
            spacing: 6,
            children: [
              if (count > 1)
                TextButton(
                  onPressed: () {
                    pause();
                    setState(tail.nextIssue);
                  },
                  child: Text(
                    t.logs.nextIssue(index: tail.issueIndex + 1, count: count),
                  ),
                ),
              if (repairable)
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
      ],
    );
  }

  Widget findBar() {
    final results = search;
    final enabled = results?.current != null;
    return Row(
      children: [
        Expanded(
          child: CallbackShortcuts(
            bindings: {
              for (final key in [
                LogicalKeyboardKey.enter,
                LogicalKeyboardKey.numpadEnter,
              ])
                for (final shift in [false, true])
                  SingleActivator(key, shift: shift): () =>
                      move(shift ? -1 : 1),
            },
            child: SearchField(
              controller: query,
              focusNode: findFocus,
              hintText: t.logs.find,
              autocorrect: false,
              height: 40,
              fill: context.colorScheme.surfaceContainerHigh,
              onChanged: filter,
              onSubmitted: () {
                move(1);
                findFocus.requestFocus();
              },
              trailing: results == null
                  ? null
                  : ConstrainedBox(
                      constraints: const BoxConstraints(maxWidth: 56),
                      child: FittedBox(
                        fit: BoxFit.scaleDown,
                        child: Semantics(
                          liveRegion: true,
                          label: enabled ? null : t.common.noSearchResults,
                          child: Text(
                            '${results.number}/${results.count}',
                            style: context.listCaptionStyle,
                          ),
                        ),
                      ),
                    ),
            ),
          ),
        ),
        if (results != null) ...[
          IconButton(
            key: ValueKey(('previous', enabled)),
            tooltip: t.logs.previousMatch,
            onPressed: enabled ? () => move(-1) : null,
            icon: const RotatedBox(
              quarterTurns: 2,
              child: GlyphIcon(Tabler.chevronDown, size: 18),
            ),
          ),
          IconButton(
            key: ValueKey(('next', enabled)),
            tooltip: t.logs.nextMatch,
            onPressed: enabled ? () => move(1) : null,
            icon: const GlyphIcon(Tabler.chevronDown, size: 18),
          ),
        ],
      ],
    );
  }

  Widget actions(LogTail tail) => Row(
    mainAxisSize: MainAxisSize.min,
    children: [
      if (tail.error case final index?)
        IconButton(
          tooltip: t.common.goToLine(line: index + 1),
          onPressed: () => locate(index),
          icon: GlyphIcon(
            Tabler.alertCircle,
            size: 18,
            color: context.colorScheme.error,
          ),
        ),
      if (following)
        IconButton(
          tooltip: t.logs.pauseFollowing,
          onPressed: pause,
          icon: const GlyphIcon(Tabler.playerPause, size: 18),
        )
      else if (paused)
        IconButton.filled(
          tooltip: t.logs.resumeLatest,
          onPressed: latest,
          icon: const GlyphIcon(Tabler.playerPlayFilled, size: 16),
        )
      else
        IconButton(
          tooltip: t.logs.latest,
          onPressed: latest,
          icon: const RotatedBox(
            quarterTurns: 1,
            child: GlyphIcon(Tabler.arrowBarToRight, size: 18),
          ),
        ),
      IconButton(
        tooltip: t.logs.copyLog,
        onPressed: () => copy(tail),
        icon: const GlyphIcon(Tabler.copy, size: 18),
      ),
      IconButton(
        tooltip: t.common.refresh,
        onPressed: () => setState(refresh),
        icon: const GlyphIcon(Tabler.refresh, size: 18),
      ),
      IconButton(
        key: ValueKey(saving),
        tooltip: t.logs.exportLog,
        onPressed: saving ? null : () => save(tail),
        icon: const GlyphIcon(Tabler.download, size: 18),
      ),
    ],
  );

  @override
  Widget build(BuildContext context) {
    final tail = log;
    if (tail == null && !readFailed) {
      return Center(
        child: AppActivity(size: 22, semanticLabel: t.logs.loadingLog),
      );
    }
    if (tail == null || tail.lines.isEmpty) {
      return Column(
        children: [
          Align(
            alignment: Alignment.centerRight,
            child: TextButton(
              onPressed: () => setState(refresh),
              child: Text(t.common.refresh),
            ),
          ),
          Expanded(
            child: readFailed
                ? Center(
                    child: Semantics(
                      liveRegion: true,
                      child: Text(t.common.logReadFailed),
                    ),
                  )
                : EmptyState(t.common.noSessionLogYet, icon: Tabler.terminal),
          ),
        ],
      );
    }
    final issue = tail.issue;
    final details =
        readFailed || saveFailed || issue != null || tail.advice.isNotEmpty;
    Widget warning(String message) =>
        Text(message, style: TextStyle(color: context.colorScheme.error));
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.keyF, control: true): find,
        const SingleActivator(LogicalKeyboardKey.keyF, meta: true): find,
        const SingleActivator(
          LogicalKeyboardKey.f5,
          includeRepeats: false,
        ): () =>
            setState(refresh),
        if (search != null) ...{
          const SingleActivator(
            LogicalKeyboardKey.escape,
            includeRepeats: false,
          ): () {
            query.clear();
            filter('');
          },
          for (final shift in [false, true]) ...{
            SingleActivator(LogicalKeyboardKey.f3, shift: shift): () =>
                move(shift ? -1 : 1),
            SingleActivator(
              LogicalKeyboardKey.keyG,
              meta: true,
              shift: shift,
            ): () =>
                move(shift ? -1 : 1),
            SingleActivator(
              LogicalKeyboardKey.keyG,
              control: true,
              shift: shift,
            ): () =>
                move(shift ? -1 : 1),
          },
        },
      },
      child: LayoutBuilder(
        builder: (context, size) {
          final compact = size.maxWidth < 560;
          return Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              if (compact) ...[
                findBar(),
                Align(alignment: Alignment.centerRight, child: actions(tail)),
              ] else
                Row(
                  spacing: 8,
                  children: [
                    Expanded(child: findBar()),
                    actions(tail),
                  ],
                ),
              if (details)
                ConstrainedBox(
                  constraints: BoxConstraints(maxHeight: size.maxHeight * .32),
                  child: SingleChildScrollView(
                    padding: const EdgeInsets.fromLTRB(6, 4, 14, 4),
                    child: Semantics(
                      liveRegion: true,
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          if (readFailed) warning(t.common.logReadFailed),
                          if (saveFailed) warning(t.logs.logSaveFailed),
                          if (issue != null)
                            issueSummary(tail, issue)
                          else if (tail.advice.isNotEmpty)
                            Text(tail.advice, style: context.listSubtitleStyle),
                        ],
                      ),
                    ),
                  ),
                ),
              const SizedBox(height: 6),
              Expanded(
                child: CallbackShortcuts(
                  bindings: {
                    const SingleActivator(LogicalKeyboardKey.pageUp): () =>
                        page(-1),
                    const SingleActivator(LogicalKeyboardKey.pageDown): () =>
                        page(1),
                    const SingleActivator(LogicalKeyboardKey.home): () =>
                        locate(0),
                    const SingleActivator(LogicalKeyboardKey.end): latest,
                  },
                  child: Focus(
                    autofocus: true,
                    child: LogConsole(
                      key: ValueKey(revision),
                      tail: tail,
                      scroll: scroll,
                      search: search,
                      activeLine: activeLine,
                      onPause: following ? pause : null,
                    ),
                  ),
                ),
              ),
            ],
          );
        },
      ),
    );
  }
}
