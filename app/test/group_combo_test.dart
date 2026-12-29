import 'dart:async';

import 'package:dimensions/group_combo.dart';
import 'package:dimensions/strings.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:prism_ui/prism_ui.dart';

void main() {
  late TextEditingController controller;
  final submitted = <String>[];
  final editor = find.byType(EditableText);
  final chevron = find.byTooltip(t.instances.chooseGroup);

  setUp(() {
    controller = TextEditingController();
    submitted.clear();
  });
  tearDown(() => controller.dispose());

  Widget combo(Iterable<String> groups) => GroupCombo(
    controller: controller,
    groups: groups,
    hint: t.instances.optionalGroup,
    autofocus: true,
    onSubmit: () => submitted.add(controller.text),
  );

  Future<void> show(
    WidgetTester tester,
    Widget child, {
    Alignment alignment = Alignment.topCenter,
  }) async {
    await tester.pumpWidget(
      PrismApp(
        localizationsDelegates: const [PrismStrings()],
        home: Align(
          alignment: alignment,
          child: SizedBox(
            width: 300,
            height: 60,
            child: SingleChildScrollView(child: child),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
  }

  testWidgets('chevron shows all trimmed names outside the scroll clip', (
    tester,
  ) async {
    controller.text = 'Custom';
    await show(tester, combo([' Cedar ', 'Cedar', 'cedar', '  ', 'Pine']));
    await tester.tap(chevron);
    await tester.pumpAndSettle();
    expect(find.text('Cedar'), findsOneWidget);
    expect(find.text('cedar'), findsOneWidget);
    expect(find.text('Pine').hitTestable(), findsOneWidget);
    expect(
      tester.getTopLeft(find.text('Cedar')).dy,
      greaterThan(tester.getBottomLeft(editor).dy),
    );
    expect(controller.text, 'Custom');
    await tester.tap(find.text('cedar'));
    await tester.pumpAndSettle();
    expect(controller.text, 'cedar');
    expect(controller.selection, const TextSelection.collapsed(offset: 5));
    expect(tester.widget<EditableText>(editor).focusNode.hasFocus, isTrue);
    expect(find.text('Pine'), findsNothing);
    expect(submitted, isEmpty);
  });

  testWidgets(
    'typing filters, but only explicit selection replaces a literal',
    (tester) async {
      await show(tester, combo(['Survival', 'Creative']));
      await tester.enterText(editor, '  rVi  ');
      await tester.pump();
      expect(find.text('Survival'), findsOneWidget);
      expect(find.text('Creative'), findsNothing);
      await tester.tap(chevron);
      await tester.pump();
      expect(find.text('Creative'), findsOneWidget);
      expect(controller.text, '  rVi  ');
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pump();
      expect(submitted, ['rVi']);
      expect(find.text('Survival'), findsNothing);

      await tester.enterText(editor, 'rea');
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
      await tester.enterText(editor, '  New  group  ');
      await tester.pump();
      expect(find.text('Creative'), findsNothing);
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.enterText(editor, '   ');
      await tester.sendKeyEvent(LogicalKeyboardKey.numpadEnter);
      expect(submitted, ['rVi', 'New  group', '']);
    },
  );

  testWidgets('late groups respect the active query and Enter chooses once', (
    tester,
  ) async {
    final groups = Completer<List<String>>();
    await show(
      tester,
      FutureBuilder(
        future: groups.future,
        builder: (_, snapshot) => combo(snapshot.data ?? const []),
      ),
    );
    await tester.enterText(editor, 'la');
    groups.complete(['Creative', 'Flat', 'Islands']);
    await tester.pumpAndSettle();
    expect(find.text('Creative'), findsNothing);
    expect(find.text('Flat'), findsOneWidget);
    expect(find.text('Islands'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await tester.pump();
    expect(controller.text, 'la');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pump();
    expect(controller.text, 'Flat');
    expect(submitted, isEmpty);
    expect(find.text('Islands'), findsNothing);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    expect(submitted, ['Flat']);
  });

  testWidgets('Escape dismisses suggestions before the sheet; outside blurs', (
    tester,
  ) async {
    var dismissed = false;
    await show(
      tester,
      CallbackShortcuts(
        bindings: {
          const SingleActivator(LogicalKeyboardKey.escape): () =>
              dismissed = true,
        },
        child: combo(['Survival']),
      ),
    );
    await tester.enterText(editor, 'sur');
    await tester.pump();
    expect(find.text('Survival'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pump();
    expect(find.text('Survival'), findsNothing);
    expect(dismissed, isFalse);
    expect(controller.text, 'sur');
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    expect(dismissed, isTrue);
    await tester.tap(chevron);
    await tester.pump();
    expect(find.text('Survival'), findsOneWidget);
    await tester.tapAt(const Offset(12, 12));
    await tester.pumpAndSettle();
    expect(find.text('Survival'), findsNothing);
    expect(tester.widget<EditableText>(editor).focusNode.hasFocus, isFalse);
  });

  testWidgets('near the bottom arrows reveal offscreen choices above', (
    tester,
  ) async {
    await show(
      tester,
      combo(List.generate(40, (i) => 'Group ${100 + i}')),
      alignment: Alignment.bottomCenter,
    );
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowUp);
    await tester.pumpAndSettle();
    final last = find.text('Group 139');
    expect(last.hitTestable(), findsOneWidget);
    expect(
      tester.getBottomLeft(last).dy,
      lessThan(tester.getTopLeft(editor).dy),
    );
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(controller.text, 'Group 139');
    expect(submitted, isEmpty);
    await tester.tap(chevron);
    await tester.pumpAndSettle();
    expect(find.text('Group 100').hitTestable(), findsOneWidget);
    await tester.drag(find.text('Group 100'), const Offset(0, -180));
    await tester.pumpAndSettle();
    expect(find.text('Group 100').hitTestable(), findsNothing);
  });
}
