import 'package:dimensions/identity.dart';
import 'package:dimensions/strings.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:prism_ui/prism_ui.dart';

void main() {
  Future<void> open(WidgetTester tester, Widget child) async {
    await tester.pumpWidget(
      PrismApp(
        localizationsDelegates: const [PrismStrings()],
        home: Builder(
          builder: (context) => Center(
            child: TextButton(
              onPressed: () => showFloatingDialog<void>(
                context: context,
                dismissible: false,
                child: child,
              ),
              child: const Text('New'),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('New'));
    await tester.pumpAndSettle();
  }

  testWidgets('Back preserves the draft and Escape closes from an editor', (
    tester,
  ) async {
    final draft = TextEditingController();
    addTearDown(draft.dispose);
    var editing = true;
    await open(
      tester,
      StatefulBuilder(
        builder: (context, update) => CreationKeys(
          key: ValueKey(editing),
          back: editing ? () => update(() => editing = false) : null,
          child: Center(
            child: editing
                ? TextField(controller: draft, autofocus: true)
                : TextButton(
                    onPressed: () => update(() => editing = true),
                    child: const Text('Next'),
                  ),
          ),
        ),
      ),
    );
    await tester.enterText(find.byType(EditableText), '26.4');
    await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.bracketLeft);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
    await tester.pumpAndSettle();
    expect(find.text('Next'), findsOneWidget);
    await tester.tap(find.text('Next'));
    await tester.pumpAndSettle();
    expect(find.text('26.4'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.byType(EditableText), findsNothing);
    expect(find.text('New').hitTestable(), findsOneWidget);
  });

  testWidgets('Escape respects install lock and works with no focused field', (
    tester,
  ) async {
    var busy = true;
    await open(
      tester,
      StatefulBuilder(
        builder: (context, update) => CreationKeys(
          child: PopScope<void>(
            canPop: !busy,
            child: Center(
              child: TextButton(
                onPressed: () => update(() => busy = false),
                child: Text(busy ? 'Installing' : 'Done'),
              ),
            ),
          ),
        ),
      ),
    );
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.text('Installing'), findsOneWidget);
    await tester.tap(find.text('Installing'));
    await tester.pumpAndSettle();
    expect(find.text('Done'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.text('New').hitTestable(), findsOneWidget);
  });
}
