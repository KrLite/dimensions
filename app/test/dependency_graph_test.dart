import 'package:dimensions/dependency_graph.dart';
import 'package:dimensions/src/rust/api.dart';
import 'package:dimensions/strings.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:prism_ui/prism_ui.dart';

const _plan = ModPlan(
  releases: [
    ModRelease(filename: 'root-1.20.jar', version: '4.8+fabric'),
    ModRelease(filename: 'a.jar', version: '2'),
    ModRelease(filename: 'b.jar', version: '3'),
    ModRelease(filename: 'shared.jar', version: '1.7-rc'),
  ],
  edges: [
    RequiredMod(parent: 'root-1.20.jar', child: 'a.jar'),
    RequiredMod(parent: 'root-1.20.jar', child: 'b.jar'),
    RequiredMod(parent: 'a.jar', child: 'shared.jar'),
    RequiredMod(parent: 'b.jar', child: 'shared.jar'),
    RequiredMod(parent: 'shared.jar', child: 'a.jar'),
  ],
  files: ['shared.jar', 'b.jar'],
  digest: 'review',
);

Widget _app(ModPlan plan, {bool narrow = false}) => PrismApp(
  localizationsDelegates: const [PrismStrings()],
  theme: ThemeData(brightness: narrow ? Brightness.dark : Brightness.light),
  textScale: narrow ? 1.5 : 1,
  builder: (context, child) => ViewScope(
    size: MediaQuery.sizeOf(context),
    isMobile: false,
    child: MediaQuery(
      data: MediaQuery.of(context).copyWith(disableAnimations: narrow),
      child: child!,
    ),
  ),
  home: Center(
    child: SizedBox(
      width: narrow ? 280 : 480,
      height: narrow ? 180 : 380,
      child: DependencyGraph(plan: plan),
    ),
  ),
);

void main() {
  testWidgets(
    'starts at the root, not the first download, and uses release versions',
    (tester) async {
      await tester.pumpWidget(_app(_plan));
      expect(find.text('4.8+fabric'), findsOneWidget);
      expect(find.text('1.7-rc'), findsOneWidget);
      expect(
        tester.getSemantics(
          find.bySemanticsLabel('root-1.20.jar\n4.8+fabric\nVerified'),
        ),
        isSemantics(isSelected: true, isButton: true, hasTapAction: true),
      );
      expect(
        find.bySemanticsLabel('b.jar\n3\nRequired by root-1.20.jar\nDownload'),
        findsOneWidget,
      );
      expect(
        find.bySemanticsLabel('shared.jar\n1.7-rc\nDownload'),
        findsOneWidget,
      );
    },
  );

  testWidgets(
    'selecting a shared node traces both directions of a cycle exactly once',
    (tester) async {
      await tester.pumpWidget(_app(_plan));
      await tester.tap(find.text('shared.jar'));
      await tester.pumpAndSettle();
      expect(find.text('shared.jar'), findsOneWidget);
      expect(
        find.bySemanticsLabel(
          'a.jar\n2\nRequires shared.jar\nRequired by shared.jar\nVerified',
        ),
        findsOneWidget,
      );
      expect(
        find.bySemanticsLabel('b.jar\n3\nRequires shared.jar\nDownload'),
        findsOneWidget,
      );
      expect(
        find.bySemanticsLabel('root-1.20.jar\n4.8+fabric\nVerified'),
        findsOneWidget,
      );
      await tester.tap(find.text('b.jar'));
      await tester.pumpAndSettle();
      expect(
        find.bySemanticsLabel(
          'shared.jar\n1.7-rc\nRequired by b.jar\nDownload',
        ),
        findsOneWidget,
      );
      expect(
        find.bySemanticsLabel(
          'root-1.20.jar\n4.8+fabric\nRequires b.jar\nVerified',
        ),
        findsOneWidget,
      );
    },
  );

  testWidgets(
    'keyboard activation retains focus and a new plan resets selection',
    (tester) async {
      await tester.pumpWidget(_app(_plan));
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(
        tester.getSemantics(find.bySemanticsLabel('a.jar\n2\nVerified')),
        isSemantics(isSelected: true, isFocused: true),
      );
      await tester.pumpWidget(
        _app(
          const ModPlan(
            releases: [ModRelease(filename: 'solo.jar', version: '1.0')],
            files: [],
            edges: [],
            digest: 'solo',
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(
        tester.getSemantics(find.bySemanticsLabel('solo.jar\n1.0\nVerified')),
        isSemantics(isSelected: true),
      );
    },
  );

  testWidgets(
    'narrow dark dialog scrolls to long releases with enlarged Chinese text and reduced motion',
    (tester) async {
      final previous = LocaleSettings.currentLocale;
      addTearDown(() => LocaleSettings.setLocaleSync(previous));
      LocaleSettings.setLocaleSync(AppLocale.zh);
      const long =
          'very-long-file-name-without-spaces-1.20.4+fabric-universal.jar';
      const version = 'release-candidate.4+build.1032-fabric';
      final plan = ModPlan(
        releases: [
          for (var i = 0; i < 63; i++)
            ModRelease(filename: '$i.jar', version: '1'),
          const ModRelease(filename: long, version: version),
        ],
        files: const [long],
        edges: [
          for (var i = 1; i < 63; i++)
            RequiredMod(parent: '0.jar', child: '$i.jar'),
          const RequiredMod(parent: '0.jar', child: long),
          const RequiredMod(parent: long, child: long),
        ],
        digest: 'large',
      );
      await tester.pumpWidget(_app(plan, narrow: true));
      expect(find.text('已校验'), findsWidgets);
      expect(find.text(long), findsNothing);
      await tester.scrollUntilVisible(find.text(long), 160, maxScrolls: 80);
      await tester.tap(find.text(long));
      await tester.pump();
      expect(find.text('待下载'), findsOneWidget);
      expect(
        tester.getSemantics(
          find.bySemanticsLabel('$long\n$version\n依赖方：$long\n待下载'),
        ),
        isSemantics(isSelected: true),
      );
      expect(tester.takeException(), isNull);
    },
  );
}
