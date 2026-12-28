import 'package:dimensions/filtered_list.dart';
import 'package:dimensions/motion.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  late ScrollController scroll;
  final builds = <int, int>{};
  setUp(() {
    scroll = ScrollController();
    builds.clear();
  });
  tearDown(() => scroll.dispose());

  Future<void> show(
    WidgetTester tester,
    List<int> ids, {
    bool animate = true,
    bool disabled = false,
    bool reduced = false,
    bool footer = false,
    String label = 'Item',
  }) => tester.pumpWidget(
    Directionality(
      textDirection: TextDirection.ltr,
      child: MediaQuery(
        data: MediaQueryData(disableAnimations: disabled || reduced),
        child: Motion(
          reduced: reduced,
          child: Center(
            child: SizedBox(
              width: 240,
              height: 180,
              child: FilteredList<({int id, String label})>(
                scroll: scroll,
                extent: 40,
                animate: animate,
                items: [for (final id in ids) (id: id, label: '$label $id')],
                id: (item) => item.id,
                row: (item) {
                  builds.update(item.id, (n) => n + 1, ifAbsent: () => 1);
                  return SizedBox.expand(
                    key: ValueKey('row ${item.id}'),
                    child: Text(item.label),
                  );
                },
                empty: const Center(child: Text('Empty')),
                footer: footer ? const Text('More') : null,
              ),
            ),
          ),
        ),
      ),
    ),
  );

  Finder row(int id) => find.byKey(ValueKey('row $id'));
  double opacity(WidgetTester tester, int id) => tester
      .widget<FadeTransition>(
        find.ancestor(of: row(id), matching: find.byType(FadeTransition)),
      )
      .opacity
      .value;

  testWidgets('Exits stay put and a reversal resumes the painted rows', (
    tester,
  ) async {
    await show(tester, [1, 2, 3, 4]);
    final position = scroll.position;
    final second = tester.getTopLeft(row(2));
    final third = tester.getTopLeft(row(3));
    builds.clear();
    await show(tester, [1, 3, 4], label: 'Updated');
    expect(scroll.position, same(position));
    expect(find.text('Updated 3'), findsOneWidget);
    expect(tester.getTopLeft(row(3)), third);
    expect(builds, {1: 1, 2: 1, 3: 1, 4: 1});
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 80));
    final moving = tester.getTopLeft(row(3));
    final fading = opacity(tester, 2);
    expect(moving.dy, inExclusiveRange(second.dy, third.dy));
    expect(tester.getTopLeft(row(2)), second);
    expect(fading, inExclusiveRange(0, 1));
    expect(builds, {1: 1, 2: 1, 3: 1, 4: 1});

    await show(tester, [1, 2, 3, 4]);
    expect(tester.getTopLeft(row(3)).dy, closeTo(moving.dy, .001));
    expect(tester.getTopLeft(row(2)), second);
    expect(opacity(tester, 2), closeTo(fading, .001));
    await tester.pumpAndSettle();
    expect(tester.getTopLeft(row(3)), third);
    expect(tester.getTopLeft(row(2)), second);
  });

  testWidgets('Consecutive insertions unfold from one gap', (tester) async {
    await show(tester, [1, 4]);
    final gap = tester.getTopLeft(row(4)).dy;
    await show(tester, [1, 2, 3, 4]);
    for (final id in [2, 3]) {
      expect(tester.getCenter(row(id)).dy, gap);
      expect(opacity(tester, id), 0);
    }
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 140));
    final second = tester.getCenter(row(2)).dy;
    final third = tester.getCenter(row(3)).dy;
    expect(second, inExclusiveRange(gap, third));
    expect(third, lessThan(tester.getTopLeft(row(4)).dy));
    final shown = opacity(tester, 2);
    expect(shown, inExclusiveRange(0, 1));
    await show(tester, [1, 4]);
    expect(tester.getCenter(row(2)).dy, closeTo(second, .001));
    expect(opacity(tester, 2), closeTo(shown, .001));
    await tester.pumpAndSettle();
    expect(row(2), findsNothing);
    expect(tester.getTopLeft(row(4)).dy, gap);
  });

  testWidgets('A survivor below the viewport comes in from the edge', (
    tester,
  ) async {
    await show(tester, List.generate(100, (i) => i));
    final top = tester.getTopLeft(row(0)).dy;
    final edge = tester.getBottomLeft(find.byType(FadedScroll)).dy;
    await show(tester, [0, 99]);
    expect(tester.getTopLeft(row(99)).dy, edge);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 140));
    expect(tester.getTopLeft(row(99)).dy, inExclusiveRange(top + 40, edge));
    await tester.pumpAndSettle();
    expect(tester.getTopLeft(row(99)).dy, top + 40);
  });

  testWidgets(
    'Refreshing and appending a page preserve the scrolled position',
    (tester) async {
      final page = List.generate(100, (i) => i);
      await show(tester, page, footer: true);
      scroll.jumpTo(scroll.position.maxScrollExtent);
      await tester.pump();
      final offset = scroll.offset;
      final last = tester.getTopLeft(row(99));
      expect(find.text('More'), findsOneWidget);
      await show(tester, page, label: 'Updated', footer: true);
      expect(scroll.offset, offset);
      expect(find.text('Updated 99'), findsOneWidget);
      await show(tester, [...page, 100, 101]);
      expect(scroll.offset, offset);
      expect(tester.getTopLeft(row(99)), last);
      expect(row(100), findsOneWidget);
      expect(find.text('More'), findsNothing);
    },
  );

  testWidgets(
    'A selection jump takes over the same scroll position mid-filter',
    (tester) async {
      final ids = List.generate(100, (i) => i);
      await show(tester, ids);
      final position = scroll.position;
      final top = tester.getTopLeft(row(0));
      await show(tester, ids.sublist(1));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 70));
      expect(scroll.position, same(position));
      expect(row(0), findsOneWidget);
      scroll.jumpTo(40 * 50);
      await tester.pump();
      expect(row(0), findsNothing);
      expect(tester.getTopLeft(row(51)), top);
      await tester.pumpAndSettle();
      expect(scroll.offset, 2000);
      expect(scroll.position, same(position));
    },
  );

  testWidgets(
    'Reduced motion fades in place, off cancels even with unchanged IDs',
    (tester) async {
      await show(tester, [1, 2, 3], reduced: true);
      final second = tester.getTopLeft(row(2));
      await show(tester, [1, 3], reduced: true);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 50));
      expect(tester.getTopLeft(row(2)), second);
      expect(tester.getTopLeft(row(3)), second);
      expect(opacity(tester, 2), inExclusiveRange(0, 1));
      await show(tester, [1, 3], disabled: true);
      expect(row(2), findsNothing);
      await show(tester, [], disabled: true);
      expect(find.text('Empty'), findsOneWidget);
      expect(row(1), findsNothing);
    },
  );

  testWidgets(
    'Clearing, restoring and disposing mid-exit release the controller',
    (tester) async {
      await show(tester, [1, 2]);
      await show(tester, []);
      expect(find.text('Empty'), findsNothing);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 60));
      final shown = opacity(tester, 1);
      await show(tester, [1, 2]);
      expect(opacity(tester, 1), closeTo(shown, .001));
      await show(tester, [], animate: false);
      expect(find.text('Empty'), findsOneWidget);
      await show(tester, [1, 2], animate: false);
      expect(tester.getTopLeft(row(2)).dy - tester.getTopLeft(row(1)).dy, 40);
      await show(tester, []);
      await tester.pumpWidget(const SizedBox.shrink());
      expect(scroll.hasClients, isFalse);
    },
  );
}
