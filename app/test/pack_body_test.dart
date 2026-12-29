import 'package:dimensions/pack_body.dart';
import 'package:dimensions/strings.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:prism_ui/prism_ui.dart';

Widget _description(
  String body,
  List<String> opened, {
  bool curseforge = false,
}) => PrismApp(
  localizationsDelegates: const [PrismStrings()],
  theme: ThemeData(brightness: curseforge ? Brightness.light : Brightness.dark),
  textScale: 1.3,
  builder: (context, child) => ViewScope(
    size: MediaQuery.sizeOf(context),
    isMobile: false,
    child: child!,
  ),
  home: Center(
    child: SizedBox(
      width: 240,
      child: SingleChildScrollView(
        child: PackBody(body: body, curseforge: curseforge, open: opened.add),
      ),
    ),
  ),
);

void main() {
  testWidgets(
    'raw HTML and inline Markdown badges keep their link when offline',
    (tester) async {
      final opened = <String>[];
      await tester.pumpWidget(
        _description('''
# 示例

<p align="center"><a href="https://example.org/home"><img alt="Home" src="https://img.shields.io/badge/test-blue"></a></p>

See [![Guide](https://example.org/guide.png)](https://example.org/docs) or [FAQ](https://example.org/faq).
''', opened),
      );
      await tester.pumpAndSettle();
      expect(find.text('示例', findRichText: true), findsOneWidget);
      await tester.tap(find.text('Home'));
      await tester.tap(find.text('Guide'));
      await tester.tapOnText(find.textRange.ofSubstring('FAQ'));
      expect(opened, [
        'https://example.org/home',
        'https://example.org/docs',
        'https://example.org/faq',
      ]);
    },
  );

  testWidgets('CurseForge only makes public HTTPS destinations actionable', (
    tester,
  ) async {
    final opened = <String>[];
    await tester.pumpWidget(
      _description(
        '''
<script>hidden script</script><iframe src="https://example.org">hidden frame</iframe>
<a href="javascript&#58;alert(1)">Script</a> <a href="file:///tmp">File</a>
<a href="//example.org">Relative</a> <a href="http://example.org">Plain</a>
<a href="https://127.0.0.1">Loopback</a> <a href="https://test.local">Local</a>
<a href="https://user@example.org">User</a>
<p><img src="asset:secret" alt="Blocked"></p>
<a href="https://example.org/page?a=1&amp;b=2"><strong>主页</strong></a>
''',
        opened,
        curseforge: true,
      ),
    );
    await tester.pumpAndSettle();
    expect(find.textContaining('hidden', findRichText: true), findsNothing);
    expect(find.text('Blocked'), findsOneWidget);
    for (final label in [
      'Script',
      'File',
      'Relative',
      'Plain',
      'Loopback',
      'Local',
      'User',
      '主页',
    ]) {
      await tester.tapOnText(find.textRange.ofSubstring(label));
    }
    expect(opened, ['https://example.org/page?a=1&b=2']);
  });

  testWidgets(
    'Video previews route validated sources without embedding scripts',
    (tester) async {
      final opened = <String>[];
      await tester.pumpWidget(
        _description(
          '''
<iframe src="https://www.youtube-nocookie.com/embed/bb8G9X5Q_4I" title="Review"></iframe>
<video title="Trailer"><source src="https://media.example.org/trailer.mp4"></video>
<video title="Private" src="https://127.0.0.1/file"></video>
<iframe title="Untrusted" src="https://other.example/embed/bb8G9X5Q_4I"></iframe>
''',
          opened,
          curseforge: true,
        ),
      );
      await tester.pumpAndSettle();
      expect(find.bySemanticsLabel('Trailer').hitTestable(), findsOneWidget);
      await tester.tap(find.bySemanticsLabel('Review'));
      await tester.pump();
      expect(find.bySemanticsLabel('Private'), findsNothing);
      expect(find.bySemanticsLabel('Untrusted'), findsNothing);
      expect(opened, ['https://www.youtube.com/watch?v=bb8G9X5Q_4I']);
    },
  );

  testWidgets(
    'narrow descriptions wrap long text and keep the end below a wide table reachable',
    (tester) async {
      final opened = <String>[];
      await tester.pumpWidget(
        _description('''
${'pack' * 300}

| Version | Loader | Dependencies | Compatibility |
| --- | --- | --- | --- |
| 1.21 | Fabric | Library | Multiplayer |

[完整说明](https://example.org/full)
''', opened),
      );
      await tester.pumpAndSettle();
      expect(find.text('Multiplayer', findRichText: true), findsOneWidget);
      final end = find.text('完整说明', findRichText: true);
      await tester.ensureVisible(end);
      await tester.pumpAndSettle();
      await tester.tapOnText(find.textRange.ofSubstring('完整说明'));
      expect(opened, ['https://example.org/full']);
      expect(tester.takeException(), isNull);
    },
  );
}
