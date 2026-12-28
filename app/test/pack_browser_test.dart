import 'package:dimensions/pack_body.dart';
import 'package:dimensions/pack_filter_menu.dart';
import 'package:dimensions/pack_results.dart';
import 'package:dimensions/src/rust/api.dart';
import 'package:dimensions/strings.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:prism_ui/prism_ui.dart';

void main() {
  test('localized download milestones never round up', () {
    expect(compactDownloads(BigInt.from(20561336), 'en'), '20.5M');
    expect(compactDownloads(BigInt.from(20561336), 'zh'), '2056万');
    expect(compactDownloads(BigInt.from(999999), 'en'), '999K');
    expect(compactDownloads(BigInt.from(9999), 'zh'), '9999');
  });
  Widget shell(Widget child) => PrismApp(
    localizationsDelegates: const [PrismStrings()],
    home: Center(child: child),
  );
  for (final cf in [false, true]) {
    testWidgets('filter subpages and active count $cf', (t) async {
      final selection = PackFilterSelection();
      await t.pumpWidget(
        shell(
          PackFilterMenu(
            selection: selection,
            curseforge: cf,
            load: () async => PackFilterOptions(
              categories: const [
                PackTag(id: 'rpg', name: 'RPG'),
                PackTag(id: 'sky', name: 'Skyblock'),
              ],
              loaders: const [],
              versions: const [
                PackTag(id: '1.21', name: '1.21'),
                PackTag(id: '1.21.1', name: '1.21.1'),
              ],
              releaseTypes: const [PackTag(id: 'release', name: 'Release')],
              majorVersions: cf ? [] : ['1.21'],
              openSource: !cf,
            ),
          ),
        ),
      );
      await t.pumpAndSettle();
      final versions = find.text(tr('Game versions', '游戏版本'));
      expect(
        find.text(tr('Open source only', '仅开源')),
        cf ? findsNothing : findsOneWidget,
      );
      await t.tap(versions);
      await t.pumpAndSettle();
      expect(find.text('1.21.1'), cf ? findsOneWidget : findsNothing);
      if (!cf) {
        await t.tap(find.text(tr('Major versions only', '仅显示主要版本')));
        await t.pumpAndSettle();
        expect(selection.count, 0);
      }
      await t.tap(find.text('1.21.1'));
      await t.pumpAndSettle();
      expect(selection.versions, {'1.21.1'});
      await t.tap(versions);
      await t.pumpAndSettle();
      await t.tap(find.text(tr('Categories', '分类')));
      await t.pumpAndSettle();
      await t.tap(find.text('RPG'));
      await t.pump();
      await t.tap(find.text('Skyblock'));
      await t.pump();
      expect(selection.count, 3);
    });
  }
  testWidgets(
    'Project header opens only its own links and stays fixed while reading',
    (t) async {
      final scroll = ScrollController();
      addTearDown(scroll.dispose);
      final project = PackProject(
        id: 'p',
        title: 'Pack',
        description: 'Description',
        author: 'Author',
        downloads: BigInt.from(20561336),
        authorUrl: 'https://modrinth.com/user/Author',
        projectUrl: 'https://modrinth.com/modpack/p',
      );
      final opened = <String>[];
      await t.pumpWidget(
        shell(
          SizedBox(
            width: 770,
            height: 350,
            child: PackResults(
              projects: [project],
              selected: project,
              choose: (_) {},
              scroll: scroll,
              curseforge: false,
              open: opened.add,
              footer: null,
              details: (_) async => PackDetails(
                body: List.generate(25, (i) => 'Paragraph $i').join('\n\n'),
                links: const [
                  PackLink(label: 'Discord', url: 'https://discord.gg/example'),
                ],
              ),
            ),
          ),
        ),
      );
      await t.pumpAndSettle();
      final author = find.text('Author').last;
      final before = t.getCenter(author);
      final body = find.byType(PackBody);
      final origin = t.getTopLeft(body);
      await t.dragFrom(origin + const Offset(30, 100), const Offset(0, -100));
      await t.pumpAndSettle();
      expect(t.getTopLeft(body).dy, lessThan(origin.dy));
      expect(t.getCenter(author), before);
      await t.tap(author);
      await t.pump();
      await t.tap(
        find.bySemanticsLabel(tr('Open modpack page', '打开整合包主页')).first,
      );
      await t.pump();
      await t.tap(find.byTooltip(tr('Project links', '相关链接')));
      await t.pumpAndSettle();
      await t.tap(find.text('Discord'));
      await t.pumpAndSettle();
      expect(opened, [
        project.authorUrl,
        project.projectUrl,
        'https://discord.gg/example',
      ]);
    },
  );
}
