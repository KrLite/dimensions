import 'package:dimensions/pack_controls.dart';
import 'package:dimensions/pack_filter_menu.dart';
import 'package:dimensions/src/rust/api.dart';
import 'package:dimensions/strings.dart' as i18n;
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:prism_ui/prism_ui.dart';

Widget _shell(Widget child) => PrismApp(
  localizationsDelegates: const [i18n.PrismStrings()],
  home: Center(child: child),
);

PackFilterOptions _options({
  List<PackTag> categories = const [],
  List<PackTag> loaders = const [],
  List<PackTag> versions = const [],
  List<PackTag> releaseTypes = const [],
  bool openSource = false,
}) => PackFilterOptions(
  categories: categories,
  loaders: loaders,
  versions: versions,
  releaseTypes: releaseTypes,
  majorVersions: const [],
  openSource: openSource,
);

Future<void> _navigate(
  WidgetTester tester, {
  required Finder from,
  required Finder to,
  required bool forward,
  required bool growing,
  bool instant = false,
}) async {
  final menu = find.byType(PackFilterMenu);
  final startHeight = tester.getSize(menu).height;
  final startX = tester.getTopLeft(from).dx;
  expect(to, findsNothing);

  // The group row and the back button share a title, but not their contents.
  await tester.tap(find.text(i18n.t.modpacks.categories));
  await tester.pump();
  final entryX = tester.getTopLeft(to).dx;
  if (instant) {
    expect(from, findsNothing);
    expect(to.hitTestable(), findsOneWidget);
  } else {
    await tester.pump(const Duration(milliseconds: 80));
    expect(
      tester.getTopLeft(from).dx,
      forward ? lessThan(startX) : greaterThan(startX),
    );
  }
  final height = tester.getSize(menu).height;
  final x = tester.getTopLeft(to).dx;

  await tester.pumpAndSettle();
  expect(from, findsNothing);
  expect(to.hitTestable(), findsOneWidget);
  final endHeight = tester.getSize(menu).height;
  final endX = tester.getTopLeft(to).dx;
  expect(endHeight, growing ? greaterThan(startHeight) : lessThan(startHeight));
  if (instant) {
    expect(height, endHeight);
    expect(x, endX);
  } else {
    expect(
      height,
      growing
          ? inExclusiveRange(startHeight, endHeight)
          : inExclusiveRange(endHeight, startHeight),
    );
    expect(
      x,
      forward ? inExclusiveRange(endX, entryX) : inExclusiveRange(entryX, endX),
    );
  }
}

void main() {
  testWidgets(
    'clear all removes every query filter but keeps display choices',
    (tester) async {
      final selection = PackFilterSelection()
        ..categories.add('category')
        ..loaders.add('loader')
        ..versions.add('version')
        ..releaseTypes.add('release')
        ..openSource = true
        ..majorOnly = false;
      await tester.pumpWidget(
        _shell(
          PackFilterMenu(
            selection: selection,
            curseforge: false,
            load: () async => _options(
              categories: const [PackTag(id: 'category', name: 'Category')],
              loaders: const [PackTag(id: 'loader', name: 'Loader')],
              versions: const [PackTag(id: 'version', name: 'Version')],
              releaseTypes: const [PackTag(id: 'release', name: 'Release')],
              openSource: true,
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      expect(selection.count, 5);
      expect(find.text('1'), findsNWidgets(4));
      expect(tester.widget<Switch>(find.byType(Switch)).value, isTrue);
      await tester.tap(find.text(i18n.t.modpacks.clearAllFilters));
      await tester.pump();

      expect(selection.categories, isEmpty);
      expect(selection.loaders, isEmpty);
      expect(selection.versions, isEmpty);
      expect(selection.releaseTypes, isEmpty);
      expect(selection.openSource, isFalse);
      expect(selection.majorOnly, isFalse);
      expect(find.text('1'), findsNothing);
      expect(tester.widget<Switch>(find.byType(Switch)).value, isFalse);
      expect(find.text(i18n.t.modpacks.clearAllFilters), findsNothing);
    },
  );

  testWidgets('clear all remains a draft until the filter popup closes', (
    tester,
  ) async {
    final selected = PackFilterSelection()..categories.add('category');
    final applied = <PackFilterSelection>[];
    await tester.pumpWidget(
      _shell(
        SizedBox(
          width: 400,
          child: PackControls(
            curseforge: false,
            sort: PackSort.relevance,
            tags: selected,
            onSort: (_) {},
            onTags: applied.add,
            categories: () async => _options(
              categories: const [PackTag(id: 'category', name: 'Category')],
            ),
            search: const SizedBox(),
          ),
        ),
      ),
    );

    await tester.tap(find.bySemanticsLabel('${i18n.t.modpacks.filters} (1)'));
    await tester.pumpAndSettle();
    await tester.tap(find.text(i18n.t.modpacks.clearAllFilters));
    await tester.pump();

    expect(selected.categories, {'category'});
    expect(applied, isEmpty);

    await tester.tapAt(const Offset(790, 590));
    await tester.pumpAndSettle();
    expect(applied, hasLength(1));
    expect(applied.single.count, 0);
  });

  testWidgets('short root and tall child resize with both page transitions', (
    tester,
  ) async {
    final categories = [
      for (var index = 0; index < 20; index++)
        PackTag(id: '$index', name: 'Category $index'),
    ];
    await tester.pumpWidget(
      _shell(
        PackFilterMenu(
          selection: PackFilterSelection(),
          curseforge: false,
          load: () async => _options(
            categories: categories,
            loaders: const [PackTag(id: 'loader', name: 'Loader')],
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    final menu = find.byType(PackFilterMenu);
    final rootHeight = tester.getSize(menu).height;

    final loaders = find.text(i18n.t.modpacks.modLoaders);
    await _navigate(
      tester,
      from: loaders,
      to: find.text('Category 0'),
      forward: true,
      growing: true,
    );

    await tester.drag(find.byType(ListView), const Offset(0, -1000));
    await tester.pumpAndSettle();
    expect(find.text('Category 19').hitTestable(), findsOneWidget);
    await tester.drag(find.byType(ListView), const Offset(0, 1000));
    await tester.pumpAndSettle();
    await _navigate(
      tester,
      from: find.text('Category 0'),
      to: loaders,
      forward: false,
      growing: false,
    );
    expect(tester.getSize(menu).height, rootHeight);
    expect(tester.takeException(), isNull);
  });

  for (final instant in [false, true]) {
    testWidgets(
      instant
          ? 'disabled motion swaps contents and height in one frame both ways'
          : 'tall root and short child slide and resize together both ways',
      (tester) async {
        await tester.pumpWidget(
          _shell(
            MediaQuery(
              data: MediaQueryData(disableAnimations: instant),
              child: PackFilterMenu(
                selection: PackFilterSelection(),
                curseforge: false,
                load: () async => _options(
                  categories: const [
                    PackTag(id: 'category', name: 'Adventure'),
                  ],
                  loaders: const [PackTag(id: 'loader', name: 'Loader')],
                  versions: const [PackTag(id: 'version', name: 'Version')],
                  releaseTypes: const [PackTag(id: 'release', name: 'Release')],
                  openSource: true,
                ),
              ),
            ),
          ),
        );
        await tester.pumpAndSettle();
        final menu = find.byType(PackFilterMenu);
        final rootHeight = tester.getSize(menu).height;
        final loaders = find.text(i18n.t.modpacks.modLoaders);
        final category = find.text('Adventure');
        await _navigate(
          tester,
          from: loaders,
          to: category,
          forward: true,
          growing: false,
          instant: instant,
        );
        await _navigate(
          tester,
          from: category,
          to: loaders,
          forward: false,
          growing: true,
          instant: instant,
        );
        expect(tester.getSize(menu).height, rootHeight);
      },
    );
  }
}
