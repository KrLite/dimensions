import 'package:dimensions/main.dart' show LogTail;
import 'package:dimensions/src/rust/api.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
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
