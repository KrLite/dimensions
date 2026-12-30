import 'dart:async';

import 'package:dimensions/pack.dart';
import 'package:dimensions/pack_body.dart';
import 'package:dimensions/pack_catalog.dart';
import 'package:dimensions/pack_filter_menu.dart';
import 'package:dimensions/pack_results.dart';
import 'package:dimensions/src/rust/api.dart';
import 'package:dimensions/src/rust/frb_generated.dart';
import 'package:dimensions/strings.dart' as i18n;
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:prism_ui/prism_ui.dart';

class _SearchBridge extends Fake implements RustLibApi {
  final searches = <Completer<PackPage>>[];
  final queries = <String>[];

  @override
  Future<PackPage> crateApiSearchModpacks({
    required bool preview,
    required bool curseforge,
    required String query,
    required int offset,
    required String sort,
    required List<String> tags,
    required List<String> loaders,
    required List<String> versions,
    required List<String> releaseTypes,
    required bool openSource,
  }) {
    expect(offset, 0);
    queries.add(query);
    final result = Completer<PackPage>();
    searches.add(result);
    return result.future;
  }

  @override
  Future<PackDetails> crateApiModpackDetails({
    required bool preview,
    required bool curseforge,
    required String project,
  }) async => const PackDetails(body: '', links: []);
}

PackPage _page(String id, {int? nextOffset}) => PackPage(
  nextOffset: nextOffset,
  projects: [
    PackProject(
      id: id,
      title: id,
      description: '',
      author: '',
      downloads: BigInt.zero,
    ),
  ],
);

void main() {
  test('localized download milestones never round up', () {
    expect(compactDownloads(BigInt.from(20561336), 'en'), '20.5M');
    expect(compactDownloads(BigInt.from(20561336), 'zh'), '2056万');
    expect(compactDownloads(BigInt.from(999999), 'en'), '999K');
    expect(compactDownloads(BigInt.from(9999), 'zh'), '9999');
  });
  Widget shell(Widget child) => PrismApp(
    localizationsDelegates: const [i18n.PrismStrings()],
    home: Center(child: child),
  );

  testWidgets('stale search results and errors cannot replace a newer query', (
    tester,
  ) async {
    final bridge = _SearchBridge();
    RustLib.initMock(api: bridge);
    addTearDown(RustLib.dispose);
    await tester.pumpWidget(
      shell(
        SizedBox(
          width: 900,
          height: 700,
          child: PackBrowser(
            preview: false,
            curseforge: false,
            onBack: () {},
            custom: null,
            submit: (_, _) {},
            catalog: PackCatalog(),
          ),
        ),
      ),
    );

    final search = find.byType(EditableText);
    await tester.enterText(search, 'old');
    await tester.pump(const Duration(milliseconds: 301));
    expect(bridge.searches, hasLength(1));
    await tester.enterText(search, 'new');
    await tester.pump(const Duration(milliseconds: 301));
    expect(bridge.searches, hasLength(2));
    bridge.searches[1].complete(_page('New result', nextOffset: 30));
    await tester.pumpAndSettle();
    bridge.searches[0].completeError('Old failure');
    await tester.pumpAndSettle();
    expect(find.text('New result'), findsWidgets);
    expect(find.textContaining('Old failure'), findsNothing);

    final more = find.text(i18n.t.modpacks.loadMore);
    expect(more, findsOneWidget);
    await tester.enterText(search, 'retry');
    await tester.pump(const Duration(milliseconds: 301));
    bridge.searches[2].completeError('Temporary failure');
    await tester.pumpAndSettle();
    expect(more, findsNothing);
    await tester.tap(find.byTooltip(i18n.t.modpacks.dismissNotice));
    await tester.pumpAndSettle();
    expect(find.text('Temporary failure'), findsNothing);
    expect(find.text('New result'), findsNothing);
    expect(more, findsNothing);
    final choose = find.widgetWithText(
      FilledButton,
      i18n.t.modpacks.chooseVersion,
    );
    expect(tester.widget<FilledButton>(choose).onPressed, isNull);
    await tester.tap(find.text(i18n.t.common.retry));
    await tester.pump();
    expect(bridge.searches, hasLength(4));
    expect(bridge.queries.last, 'retry');
    bridge.searches[3].complete(_page('Retried result'));
    await tester.pumpAndSettle();
    expect(find.text('Retried result'), findsWidgets);
    expect(tester.widget<FilledButton>(choose).onPressed, isNotNull);
    expect(find.textContaining('Temporary failure'), findsNothing);
  });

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
      final versions = find.text(i18n.t.modpacks.gameVersions);
      expect(
        find.text(i18n.t.modpacks.openSourceOnly),
        cf ? findsNothing : findsOneWidget,
      );
      await t.tap(versions);
      await t.pumpAndSettle();
      expect(find.text('1.21.1'), cf ? findsOneWidget : findsNothing);
      if (!cf) {
        await t.tap(find.text(i18n.t.modpacks.majorVersionsOnly));
        await t.pumpAndSettle();
        expect(selection.count, 0);
      }
      await t.tap(find.text('1.21.1'));
      await t.pumpAndSettle();
      expect(selection.versions, {'1.21.1'});
      await t.tap(versions);
      await t.pumpAndSettle();
      await t.tap(find.text(i18n.t.modpacks.categories));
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
                  PackLink(label: 'Other', url: 'https://example.org/donate'),
                ],
              ),
            ),
          ),
        ),
      );
      await t.pumpAndSettle();
      final count = find.text('20.5M').first;
      expect(
        t.getCenter(count).dy,
        greaterThan(t.getCenter(find.text('Author').first).dy),
      );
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
      await t.tap(find.bySemanticsLabel(i18n.t.modpacks.openModpackPage).first);
      await t.pump();
      await t.tap(find.byTooltip(i18n.t.modpacks.projectLinks));
      await t.pumpAndSettle();
      expect(find.text(i18n.t.modpacks.sponsor), findsOneWidget);
      expect(find.text(i18n.t.modpacks.other), findsOneWidget);
      expect(
        t.getCenter(find.text(i18n.t.modpacks.sponsor)).dy,
        lessThan(t.getCenter(find.text(i18n.t.modpacks.other)).dy),
      );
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
