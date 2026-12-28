import 'package:dimensions/main.dart' show LogTail;
import 'package:dimensions/src/rust/api.dart';
import 'package:dimensions/strings.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  setUp(() => LocaleSettings.setLocaleSync(AppLocale.en));
  tearDown(() => LocaleSettings.setLocaleSync(AppLocale.en));

  test('system follows supported locales and explicit choice wins', () {
    expect(resolveLanguage('system', const Locale('zh', 'CN')), AppLocale.zh);
    expect(resolveLanguage('system', const Locale('zh', 'TW')), AppLocale.en);
    expect(resolveLanguage('system', const Locale('fr')), AppLocale.en);
    expect(resolveLanguage('zh', const Locale('en')), AppLocale.zh);
    expect(resolveLanguage('en', const Locale('zh')), AppLocale.en);
  });

  testWidgets('open surfaces update when the user switches language', (
    tester,
  ) async {
    await tester.pumpWidget(
      TranslationProvider(
        child: Builder(
          builder: (context) => Text(
            context.t.common.newInstance,
            textDirection: TextDirection.ltr,
          ),
        ),
      ),
    );
    expect(find.text('New Instance'), findsOneWidget);
    applyLanguage('zh');
    await tester.pumpAndSettle();
    expect(find.text('新建实例'), findsOneWidget);
    final prism = await const PrismStrings().load(const Locale('zh'));
    expect(prism.cancel, '取消');
    applyLanguage('en');
    await tester.pumpAndSettle();
    expect(find.text('New Instance'), findsOneWidget);
  });

  test(
    'localize counts and structured advice without changing technical output',
    () {
      expect(t.projects.taskCount(count: 1), '1 task');
      expect(t.projects.taskCount(count: 2), '2 tasks');
      final report = LogTail(
        const SessionReport(
          text: 'java.lang.OutOfMemoryError',
          culprit: 0,
          issues: [],
          advice: 'Memory error',
          diagnosticCode: 'out_of_memory',
        ),
      );
      expect(report.advice, contains('Raise'));
      applyLanguage('zh');
      expect(t.projects.taskCount(count: 2), '2 个任务');
      expect(report.advice, contains('提高'));
      expect(report.exportText(), contains('java.lang.OutOfMemoryError'));
      expect(report.advance(report.report, atBottom: true), same(report));
    },
  );
}
