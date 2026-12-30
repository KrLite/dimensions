import 'package:dimensions/identity.dart';
import 'package:dimensions/pack.dart';
import 'package:dimensions/group_combo.dart';
import 'package:dimensions/src/rust/api.dart';
import 'package:dimensions/src/rust/frb_generated.dart';
import 'package:dimensions/strings.dart';
import 'package:dimensions/tabler.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:prism_ui/icons/icons.dart';
import 'package:prism_ui/prism_ui.dart';

class _Bridge extends Fake implements RustLibApi {
  @override
  Future<List<String>> crateApiInstanceGroups({required bool preview}) async =>
      const [];
}

void main() {
  setUpAll(() => RustLib.initMock(api: _Bridge()));
  tearDownAll(RustLib.dispose);

  for (final size in [
    const Size(500, 412),
    const Size(340, 335),
    const Size(500, 548),
  ]) {
    testWidgets('Install details scroll independently at $size', (
      tester,
    ) async {
      final draft = InstanceDraft();
      addTearDown(draft.dispose);
      final chosen = <String>{};
      final pack = PackReview(
        name: 'Pack',
        version: '26.3',
        loader: 'Fabric',
        digest: 'hash',
        optional: const ['mods/optional.jar'],
        requiredFiles: List.generate(70, (i) => 'mods/file-$i.jar'),
        overrides: const [],
      );
      await tester.pumpWidget(
        PrismApp(
          localizationsDelegates: const [PrismStrings()],
          home: Center(
            child: SizedBox.fromSize(
              size: size,
              child: PackContents(
                pack: pack,
                draft: draft,
                selected: chosen,
                preview: true,
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final buttons = find.byType(ConnectedButton);
      final position = tester.getTopLeft(buttons.first);
      expect(position.dx, tester.getTopLeft(find.byType(GroupCombo)).dx);
      expect(position.dx, tester.getTopLeft(find.byType(GridView)).dx);
      final manifest = find.byType(CustomScrollView);
      expect(tester.getSize(manifest).height, greaterThanOrEqualTo(68));
      final first = find.text('mods/optional.jar');
      await tester.scrollUntilVisible(
        first,
        40,
        scrollable: find.descendant(
          of: manifest,
          matching: find.byType(Scrollable),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(first);
      await tester.pumpAndSettle();
      expect(chosen, {'mods/optional.jar'});
      await tester.drag(manifest, const Offset(0, -250));
      await tester.pumpAndSettle();
      expect(tester.getTopLeft(buttons.first), position);
      expect(first.hitTestable(), findsNothing);
    });
  }

  for (final width in [320.0, 500.0]) {
    testWidgets('icon category press stays visible at ${width.toInt()}px', (
      tester,
    ) async {
      final draft = InstanceDraft();
      addTearDown(draft.dispose);
      await tester.pumpWidget(
        PrismApp(
          localizationsDelegates: const [PrismStrings()],
          home: Center(
            child: SizedBox(
              width: width,
              child: InstanceIdentity(draft: draft, preview: true),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      final picker = find.byTooltip('Import icon');
      final picture = tester.widget<GlyphIcon>(
        find.descendant(of: picker, matching: find.byType(GlyphIcon)),
      );
      expect(picture.glyph, Tabler.photo);
      expect(picture.size, 17);
      final buttons = find.byType(ConnectedButton);
      expect(buttons, findsNWidgets(3));
      expect(
        tester.getTopLeft(buttons.first).dx,
        tester.getTopLeft(find.byType(GroupCombo)).dx,
      );
      final gesture = await tester.startGesture(
        tester.getCenter(buttons.first),
      );
      await tester.pump(const Duration(milliseconds: 200));

      final region = find.descendant(
        of: buttons.first,
        matching: find.byType(PressRegion),
      );
      final box = tester.renderObject<RenderBox>(region);
      final painted = ElasticPress.paintBoundsOf(box);
      expect(painted.left, greaterThanOrEqualTo(-8.01));
      expect(painted.top, greaterThanOrEqualTo(-8.01));
      expect(painted.right, lessThanOrEqualTo(box.size.width + 8.01));
      expect(painted.bottom, lessThanOrEqualTo(box.size.height + 8.01));
      expect(tester.takeException(), isNull);

      await gesture.up();
      await tester.pumpAndSettle();
    });
  }
}
