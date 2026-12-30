import 'dart:async';
import 'dart:ui' show PointerDeviceKind;

import 'package:dimensions/main.dart' show Workspace;
import 'package:dimensions/motion.dart';
import 'package:dimensions/src/rust/api.dart';
import 'package:dimensions/src/rust/frb_generated.dart';
import 'package:dimensions/strings.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:prism_ui/prism_ui.dart';

const _a = Profile(id: 'a', name: 'Alex', selected: true, local: true);
const _b = Profile(id: 'b', name: 'Blake', selected: false, local: true);
const _c = Profile(id: 'c', name: 'Casey', selected: false, local: true);

class _Bridge extends Fake implements RustLibApi {
  @override
  Future<void> crateApiRecoverBranches({required bool preview}) async {}

  @override
  Future<ContinueTarget?> crateApiContinueTarget({
    required bool preview,
  }) async => null;

  List<Profile> profiles = const [];
  OfflineSkin? skin;
  Future<OfflineSkin> Function(OfflineSkin)? saveSkin;
  Future<List<Profile>> Function(String name)? create;
  Future<List<Profile>> Function(String id, bool remove)? choose;

  @override
  Future<AppSettings> crateApiSettingsGet({required bool preview}) async =>
      const AppSettings(
        accent: 'purple',
        customHue: 261,
        appIcon: 'obsidian',
        darkAppIcon: 'obsidian',
        useDarkAppIcon: false,
        language: 'system',
        appearance: 'system',
        motion: 'full',
        memoryMb: 2048,
        javaRuntimes: [],
        games: '',
      );

  @override
  Future<List<SessionProbe>> crateApiSessionProbes({
    required bool preview,
    required List<TrackedSession> tracked,
  }) async => const [];

  @override
  Future<List<Instance>> crateApiListInstances({required bool preview}) async =>
      const [];

  @override
  Future<List<Profile>> crateApiAccountsList({required bool preview}) async =>
      profiles;

  @override
  Future<bool> crateApiMirrorEnabled({required bool preview}) async => false;

  @override
  Future<List<String>> crateApiInstanceGroups({required bool preview}) async =>
      const [];

  @override
  Future<List<InstanceLayout>> crateApiInstanceLayouts({
    required bool preview,
  }) async => const [];

  @override
  Future<OfflineSkin> crateApiOfflineSkin({
    required bool preview,
    required String id,
  }) async => skin ?? (throw 'Skin unavailable');

  @override
  Future<OfflineSkin> crateApiSetOfflineSkin({
    required bool preview,
    required String id,
    required String name,
    required bool slim,
    String? path,
  }) async =>
      skin = await saveSkin!(OfflineSkin(name: name, slim: slim, path: path));

  @override
  Future<List<Profile>> crateApiCreateOfflineAccount({
    required bool preview,
    required String name,
  }) async => profiles = await create!(name);

  @override
  Future<List<Profile>> crateApiChooseProfile({
    required bool preview,
    required String id,
    required bool remove,
  }) async => profiles = await choose!(id, remove);
}

void main() {
  final bridge = _Bridge();

  setUpAll(() => RustLib.initMock(api: bridge));
  tearDownAll(RustLib.dispose);

  Future<void> open(
    WidgetTester tester,
    List<Profile> profiles, {
    bool reduced = false,
    bool disabled = false,
    OfflineSkin? skin = const OfflineSkin(name: 'steve', slim: false),
  }) async {
    bridge
      ..profiles = profiles
      ..skin = skin
      ..saveSkin = null
      ..create = null
      ..choose = null;
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      const MethodChannel('dev.krlite.dimensions/icon'),
      (_) async => true,
    );
    await tester.pumpWidget(
      PrismApp(
        localizationsDelegates: const [PrismStrings()],
        builder: (context, child) {
          final media = MediaQuery.of(context);
          return MediaQuery(
            data: media.copyWith(disableAnimations: reduced || disabled),
            child: Motion(
              reduced: reduced,
              child: ViewScope(
                size: media.size,
                isMobile: false,
                child: child!,
              ),
            ),
          );
        },
        home: Workspace(key: UniqueKey()),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Accounts'));
    await tester.pumpAndSettle();
  }

  Future<void> beginAdd(WidgetTester tester, String name) async {
    await tester.tap(find.text('Add account'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Add offline account'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextFormField), name);
    await tester.pump();
    await tester.tap(find.text('Add'));
    await tester.pump();
    await tester.pump();
    await tester.pump();
  }

  Future<void> beginRemove(WidgetTester tester, String name) async {
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer();
    await mouse.moveTo(tester.getCenter(find.text(name)));
    await tester.pump();
    await tester.tap(find.byTooltip('Remove account').hitTestable());
    await mouse.removePointer();
    await tester.pump();
    await tester.pump();
    await tester.pump();
  }

  double top(WidgetTester tester, String text) =>
      tester.getTopLeft(find.text(text)).dy;

  Finder rowFrame(String text) => find
      .ancestor(of: find.text(text), matching: find.byType(FadeTransition))
      .first;

  FadeTransition rowFade(WidgetTester tester, String text) =>
      tester.widget<FadeTransition>(rowFrame(text));

  double rowTop(WidgetTester tester, String text) =>
      tester.getTopLeft(rowFrame(text)).dy;

  testWidgets('an unreadable skin can be replaced without writing on cancel', (
    tester,
  ) async {
    await open(tester, const [_a], skin: null);
    expect(find.text('Skin unavailable'), findsOneWidget);
    await tester.tap(find.byTooltip('Change skin'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Ari'));
    await tester.pump();
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(bridge.skin, isNull);

    await tester.tap(find.byTooltip('Change skin'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Standard Arms'));
    await tester.pumpAndSettle();
    expect(find.text('Steve (Standard Arms)'), findsOneWidget);
    await tester.tap(find.text('Alex (Thin Arms)'));
    await tester.pumpAndSettle();
    expect(find.text('Thin Arms'), findsOneWidget);
    bridge.saveSkin = (skin) async => skin;
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(bridge.skin, const OfflineSkin(name: 'alex', slim: true));
    await tester.tap(find.byTooltip('Change skin'));
    await tester.pumpAndSettle();
    expect(find.text('Thin Arms'), findsOneWidget);
  });

  testWidgets('a pending skin save blocks keyboard cancellation and back', (
    tester,
  ) async {
    await open(tester, const [_a]);
    await tester.tap(find.byTooltip('Change skin'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Ari'));
    await tester.pump();
    final pending = Completer<OfflineSkin>();
    bridge.saveSkin = (_) => pending.future;
    Focus.of(tester.element(find.text('Save'))).requestFocus();
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    for (final label in [
      'Standard Arms',
      'Steve',
      'Choose PNG…',
      'Cancel',
      'Save',
    ]) {
      expect(
        Focus.of(tester.element(find.text(label))).canRequestFocus,
        isFalse,
        reason: label,
      );
    }
    pending.completeError('Skin write failed');
    await tester.pumpAndSettle();
    expect(find.text('Skin write failed'), findsOneWidget);
    bridge.saveSkin = (skin) async => skin;
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(bridge.skin, const OfflineSkin(name: 'ari', slim: false));
    expect(find.text('Save'), findsNothing);
  });

  testWidgets(
    'an ID insertion expands from its gap while rows move and the add card stays alive',
    (tester) async {
      await open(tester, const [_a, _b]);
      final alex = top(tester, 'Alex');
      final blake = top(tester, 'Blake');
      final add = top(tester, 'Add account');
      final pending = Completer<List<Profile>>();
      bridge.create = (_) => pending.future;

      await beginAdd(tester, 'Casey');
      final addElement = find.text('Add account').evaluate().single;
      final addFocus = Focus.of(addElement);
      addFocus.requestFocus();
      await tester.pump();
      pending.complete(const [_c, _a, _b]);
      await tester.pump();
      await tester.pump();
      await tester.pump();

      expect(top(tester, 'Alex'), alex);
      expect(top(tester, 'Blake'), blake);
      expect(rowFade(tester, 'Alex').opacity.value, 1);
      expect(rowFade(tester, 'Blake').opacity.value, 1);
      expect(find.text('Add account').evaluate().single, same(addElement));
      expect(addFocus.hasFocus, isTrue);

      await tester.pump(const Duration(milliseconds: 130));
      expect(top(tester, 'Alex'), greaterThan(alex));
      expect(top(tester, 'Alex'), lessThan(top(tester, 'Blake')));
      expect(top(tester, 'Add account'), greaterThan(add));
      expect(rowFade(tester, 'Casey').opacity.value, inExclusiveRange(0, 1));
      final scale = tester.widget<Transform>(
        find
            .ancestor(of: find.text('Casey'), matching: find.byType(Transform))
            .first,
      );
      expect(scale.transform.storage[5], inExclusiveRange(.92, 1));
      expect(find.text('Add account').evaluate().single, same(addElement));
      expect(addFocus.hasFocus, isTrue);

      await tester.pumpAndSettle();
      expect(top(tester, 'Casey'), lessThan(top(tester, 'Alex')));
      expect(top(tester, 'Alex'), lessThan(top(tester, 'Blake')));
      expect(top(tester, 'Blake'), lessThan(top(tester, 'Add account')));
    },
  );

  testWidgets(
    'a removed active row fades where it was while followers collapse inertly',
    (tester) async {
      await open(tester, const [_a, _b, _c]);
      final alex = rowTop(tester, 'Alex');
      final blake = rowTop(tester, 'Blake');
      final head = find.byTooltip('Change skin').evaluate().first;
      bridge.choose = (id, remove) async {
        expect((id, remove), ('a', true));
        return const [
          Profile(id: 'b', name: 'Blake', selected: true, local: true),
          _c,
        ];
      };

      await beginRemove(tester, 'Alex');
      await tester.pump(const Duration(milliseconds: 55));

      expect(rowTop(tester, 'Alex'), closeTo(alex, .01));
      expect(rowFade(tester, 'Alex').opacity.value, inExclusiveRange(0, 1));
      expect(rowTop(tester, 'Blake'), inExclusiveRange(alex, blake));
      expect(find.text('Alex').hitTestable(), findsNothing);
      expect(find.byTooltip('Remove account').hitTestable(), findsNothing);
      expect(
        find.byTooltip('Change skin').evaluate().any((e) => identical(e, head)),
        isTrue,
      );

      await tester.pumpAndSettle();
      expect(find.text('Alex'), findsNothing);
      expect(rowTop(tester, 'Blake'), closeTo(alex, .01));
    },
  );

  testWidgets(
    'empty, first and last changes can reverse during an active flight',
    (tester) async {
      await open(tester, const []);
      bridge.create = (_) async => const [_a];
      await beginAdd(tester, 'Alex');
      expect(rowFade(tester, 'Alex').opacity.value, 0);
      await tester.pumpAndSettle();

      bridge.create = (_) async => const [_b, _a];
      await beginAdd(tester, 'Blake');
      await tester.pump(const Duration(milliseconds: 70));
      await tester.pumpAndSettle();

      bridge.choose = (id, remove) async => const [_a];
      await beginRemove(tester, 'Blake');
      await tester.pumpAndSettle();

      bridge.create = (_) async => const [_a, _c];
      await beginAdd(tester, 'Casey');
      await tester.pumpAndSettle();

      bridge.choose = (id, remove) async => switch ((id, remove)) {
        ('c', true) => const [
          Profile(id: 'a', name: 'Alex', selected: false, local: true),
        ],
        ('a', false) => const [
          _a,
          Profile(id: 'c', name: 'Casey', selected: false, local: true),
        ],
        _ => throw StateError('Unexpected change'),
      };
      await beginRemove(tester, 'Casey');
      await tester.pump(const Duration(milliseconds: 45));
      final shown = rowFade(tester, 'Casey').opacity.value;
      await tester.tap(find.text('Alex'));
      await tester.pump();
      await tester.pump();
      expect(find.text('Casey'), findsOneWidget);
      expect(rowFade(tester, 'Casey').opacity.value, closeTo(shown, .01));
      await tester.pumpAndSettle();
      expect(rowFade(tester, 'Casey').opacity.value, 1);
      expect(find.text('Add account'), findsOneWidget);
    },
  );

  testWidgets('failed writes and same-ID updates do not replay insertion', (
    tester,
  ) async {
    await open(tester, const [_a, _b]);
    final add = top(tester, 'Add account');
    bridge.create = (_) async => throw 'Save failed';
    await beginAdd(tester, 'Casey');
    await tester.pumpAndSettle();
    expect(find.text('Save failed'), findsOneWidget);
    expect(top(tester, 'Add account'), add);
    expect(rowFade(tester, 'Alex').opacity.value, 1);
    expect(rowFade(tester, 'Blake').opacity.value, 1);

    bridge.choose = (_, _) async => const [
      Profile(id: 'a', name: 'Alex', selected: false, local: true),
      Profile(id: 'b', name: 'Blake', selected: true, local: true),
    ];
    await tester.tap(find.text('Blake'));
    await tester.pump();
    expect(top(tester, 'Add account'), add);
    expect(rowFade(tester, 'Alex').opacity.value, 1);
    expect(rowFade(tester, 'Blake').opacity.value, 1);
  });

  testWidgets(
    'reduced motion fades in place and disabled motion is immediate',
    (tester) async {
      await open(tester, const [_a, _b], reduced: true);
      final alex = rowTop(tester, 'Alex');
      bridge.choose = (_, _) async => const [
        Profile(id: 'b', name: 'Blake', selected: true, local: true),
      ];
      await beginRemove(tester, 'Alex');
      expect(rowTop(tester, 'Blake'), closeTo(alex, .01));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 1));
      await tester.pump(const Duration(milliseconds: 55));
      expect(rowTop(tester, 'Alex'), closeTo(alex, .01));
      expect(rowFade(tester, 'Alex').opacity.value, inExclusiveRange(0, 1));
      await tester.pumpAndSettle();

      await open(tester, const [_a, _b], disabled: true);
      bridge.choose = (_, _) async => const [
        Profile(id: 'b', name: 'Blake', selected: true, local: true),
      ];
      await beginRemove(tester, 'Alex');
      expect(find.text('Alex'), findsNothing);
      expect(rowTop(tester, 'Blake'), closeTo(alex, .01));
    },
  );
}
