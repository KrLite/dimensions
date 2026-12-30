import 'package:dimensions/main.dart'
    show LogConsole, LogLine, LogSearch, LogTail;
import 'package:dimensions/src/rust/api.dart';
import 'package:dimensions/strings.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:prism_ui/prism_ui.dart';

void main() {
  test('the record level wins over words in the message', () {
    const levels = {
      '[14:05:22] [Render thread/INFO]: No error': 'INFO',
      '[INFO] Error handling enabled': 'INFO',
      '[14:05:22.123] [main/warn]: Error loading class': 'WARN',
      '2026-01-02T12:34:56Z [worker/DEBUG]: WARN': 'DEBUG',
      '[WARNING] Deprecated option': 'WARN',
      '[main/FATAL]: Cannot start': 'ERROR',
      'Caused by: java.io.IOException: Connection closed': 'ERROR',
      'java.lang.OutOfMemoryError: Java heap space': 'ERROR',
      'FAILURE: Build failed with an exception.': 'ERROR',
      'BUILD FAILED in 2s': 'ERROR',
      'An INFO message mentioning an ERROR': '',
      '  at example.Loader.load(Loader.java:10)': '',
      '': '',
    };
    for (final entry in levels.entries) {
      expect(LogLine(entry.key).severity, entry.value, reason: entry.key);
    }
  });

  test('find navigates literal occurrences, not lines, in both directions', () {
    final search = LogSearch(['[a.b] [A.B]', '', '[axb]', '错误 [A.B]'], '[a.b]');
    expect(search.count, 3);
    expect(search.current, (line: 0, start: 0));
    search.move(-1);
    expect(search.number, 3);
    expect(search.current, (line: 3, start: 3));
    search.move(1);
    expect(search.number, 1);
    search.move(1);
    expect(search.current, (line: 0, start: 6));
    final missing = LogSearch(['a', 'b'], 'a b')..move(-1);
    expect(missing.number, 0);
    expect(missing.current, isNull);
  });

  test('highlights cross token boundaries without altering copied text', () {
    final colors = ColorScheme.fromSeed(seedColor: const Color(0xff7050be));
    const text = '[12:34:56] [main/ERROR]: retry /error]';
    final line = LogLine(text);
    final plain = line.span(colors);
    TextStyle? styleOf(TextSpan span, String part) => span.children!
        .whereType<TextSpan>()
        .singleWhere((s) => s.text == part)
        .style;
    expect(styleOf(plain, '[12:34:56]')?.color, colors.onSurfaceVariant);
    expect(styleOf(plain, 'ERROR')?.color, colors.error);
    final search = LogSearch([text], '/error]')..move(1);
    final marked = line.span(
      colors,
      search: search,
      active: search.current!.start,
    );
    expect(marked.toPlainText(), text);
    expect(
      styleOf(marked, '/ERROR]')?.backgroundColor,
      colors.primaryContainer,
    );
    expect(styleOf(marked, '/error]')?.backgroundColor, colors.primary);
  });

  testWidgets(
    'mouse selection pauses the console without dragging its scroll position',
    (tester) async {
      final scroll = ScrollController(keepScrollOffset: false);
      addTearDown(scroll.dispose);
      final tail = LogTail(
        SessionReport(
          text: List.generate(40, (i) => 'message number $i').join('\n'),
          culprit: -1,
          advice: '',
          issues: const [],
        ),
        live: true,
      );
      var paused = false;
      await tester.pumpWidget(
        PrismApp(
          localizationsDelegates: const [PrismStrings()],
          home: Center(
            child: SizedBox(
              width: 280,
              height: 180,
              child: LogConsole(
                scroll: scroll,
                tail: tail,
                onPause: () => paused = true,
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final center = tester.getCenter(find.byType(LogConsole));
      final before = scroll.offset;
      final mouse = await tester.startGesture(
        center - const Offset(60, 20),
        kind: PointerDeviceKind.mouse,
      );
      await mouse.moveBy(const Offset(24, 16));
      await mouse.moveBy(const Offset(16, 16));
      await tester.pump();
      expect(paused, isTrue);
      expect(scroll.offset, before);
      await mouse.up();
      await tester.pump();
      paused = false;
      tester.binding.handlePointerEvent(
        PointerScrollEvent(position: center, scrollDelta: const Offset(0, -48)),
      );
      await tester.pump();
      expect(scroll.offset, lessThan(before));
      expect(paused, isTrue);
    },
  );

  test('export numbers blank lines and locates the error in the excerpt', () {
    final tail = LogTail(
      const SessionReport(
        text: 'start\n\n异常',
        culprit: 2,
        advice: 'Check Java',
        issues: [],
      ),
    );
    final text = tail.exportText();
    expect(text, contains('line 3 of this excerpt'));
    expect(text, contains('Check Java'));
    expect(text, endsWith('1  start\n2  \n3  异常\n'));
  });

  test('a first-line error is distinct from a clean log', () {
    final first = LogTail(
      const SessionReport(text: 'failure', culprit: 0, advice: '', issues: []),
    );
    expect(first.culprit, 0);
    expect(first.origin, 0);
    expect(first.exportText(), contains('line 1 of this excerpt'));
    final clean = LogTail(
      const SessionReport(text: 'running', culprit: -1, advice: '', issues: []),
    );
    expect(clean.culprit, isNull);
    expect(clean.exportText(), isNot(contains('Error:')));
  });

  test('live updates preserve a reviewed snapshot until following resumes', () {
    final clean = LogTail(
      const SessionReport(text: 'running', culprit: -1, advice: '', issues: []),
    );
    const failure = SessionReport(
      text: 'running\nfailure',
      culprit: 1,
      advice: '',
      issues: [],
    );
    expect(clean.advance(failure, atBottom: false), same(clean));
    final live = clean.advance(failure, atBottom: true);
    expect(live.lines.last, 'failure');
    expect(live.error, 1);
    expect(live.origin, isNull);
    live.origin = live.error;
    SessionReport snapshot(int culprit) => SessionReport(
      text: failure.text,
      culprit: culprit,
      advice: '',
      issues: [],
    );
    expect(live.advance(snapshot(1), atBottom: true), same(live));
    final revised = live.advance(snapshot(0), atBottom: true);
    expect(revised.error, 0);
    expect(revised.origin, isNull);
    expect(live.origin, 1);
  });
}
