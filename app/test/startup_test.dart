import 'package:dimensions/main.dart' show Workspace;
import 'package:dimensions/src/rust/api.dart';
import 'package:dimensions/src/rust/frb_generated.dart';
import 'package:dimensions/strings.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:prism_ui/prism_ui.dart';

class _Bridge extends Fake implements RustLibApi {
  String? failure;
  String signInError = 'Sign-in unavailable';

  Future<T> read<T>(String step, T value) async {
    if (step == failure) throw '$step unavailable';
    return value;
  }

  @override
  Future<AppSettings> crateApiSettingsGet({required bool preview}) => read(
    'settings',
    const AppSettings(
      appIcon: 'obsidian',
      darkAppIcon: 'obsidian',
      useDarkAppIcon: false,
      language: 'system',
      appearance: 'system',
      motion: 'off',
      memoryMb: 2048,
      javaRuntimes: [],
      games: '',
    ),
  );

  @override
  Future<List<RunningGame>> crateApiRunningGames({required bool preview}) =>
      read('games', const [
        RunningGame(id: 'client', pid: 42, started: 1, demo: false),
      ]);

  @override
  Future<List<Instance>> crateApiListInstances({required bool preview}) =>
      read('instances', const <Instance>[]);

  @override
  Future<List<Instance>> crateApiDevelopmentInstances({
    required bool preview,
  }) => read('clients', const <Instance>[]);

  @override
  Future<List<Profile>> crateApiAccountsList({required bool preview}) =>
      read('accounts', const [
        Profile(id: 'local', name: 'Alex', selected: true, local: true),
        Profile(
          id: '00000000000000000000000000000000',
          name: 'Steve',
          selected: false,
          local: false,
        ),
      ]);

  @override
  Future<bool> crateApiMirrorEnabled({required bool preview}) =>
      read('mirror', false);

  @override
  Future<List<InstanceLayout>> crateApiInstanceLayouts({
    required bool preview,
  }) async => [];

  @override
  Future<List<Profile>> crateApiSignIn({required bool preview}) async =>
      throw signInError;

  @override
  Future<String?> crateApiAccountSkin({
    required bool preview,
    required String id,
  }) async => throw 'Artwork unavailable';

  @override
  Future<OfflineSkin> crateApiOfflineSkin({
    required bool preview,
    required String id,
  }) => read('skin', const OfflineSkin(name: 'steve', slim: false));

  @override
  Future<OfflineSkin> crateApiSetOfflineSkin({
    required bool preview,
    required String id,
    required String name,
    required bool slim,
    String? path,
  }) => read('save', OfflineSkin(name: name, slim: slim));
}

void main() {
  final bridge = _Bridge();
  setUpAll(() => RustLib.initMock(api: bridge));
  tearDownAll(RustLib.dispose);

  Future<void> open(WidgetTester tester, {String? failure}) async {
    bridge.failure = failure;
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      const MethodChannel('dev.krlite.dimensions/icon'),
      (_) async => true,
    );
    await tester.pumpWidget(
      PrismApp(
        localizationsDelegates: const [PrismStrings()],
        builder: (context, child) => ViewScope(
          size: MediaQuery.sizeOf(context),
          isMobile: false,
          child: child!,
        ),
        home: const Workspace(),
      ),
    );
    await tester.pumpAndSettle();
  }

  Future<void> tap(WidgetTester tester, Finder target) async {
    await tester.tap(target);
    await tester.pumpAndSettle();
  }

  Future<void> signIn(WidgetTester tester, String failure) async {
    bridge.signInError = failure;
    await tap(tester, find.text('Add account'));
    await tap(tester, find.text('Sign in with Microsoft'));
  }

  for (final step in [
    'settings',
    'games',
    'instances',
    'clients',
    'accounts',
    'mirror',
  ]) {
    testWidgets('Home can retry $step after navigating away', (tester) async {
      await open(tester, failure: step);
      expect(find.text('$step unavailable'), findsOneWidget);
      await tap(tester, find.text('Library'));
      await tap(tester, find.text('Home'));
      expect(find.text('$step unavailable'), findsOneWidget);
      bridge.failure = null;
      await tap(tester, find.text('Retry'));
      expect(find.text('New Instance'), findsOneWidget);
      expect(find.text('$step unavailable'), findsNothing);
    });
  }

  testWidgets('startup recovery and dismissible errors are independent', (
    tester,
  ) async {
    await open(tester, failure: 'games');
    await tap(tester, find.byTooltip('Accounts'));
    await signIn(tester, 'Login failed');
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.text('Login failed'), findsOneWidget);
    await tap(tester, find.byTooltip('Close'));
    expect(find.text('Login failed'), findsNothing);
    expect(find.text('games unavailable'), findsOneWidget);
    await tap(tester, find.byTooltip('Accounts'));
    await signIn(tester, 'Login failed again');
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    bridge.failure = null;
    await tap(tester, find.text('Retry'));
    expect(find.text('New Instance'), findsOneWidget);
    expect(find.text('Login failed again'), findsOneWidget);
  });

  testWidgets('only sign-in cancellation is silent', (tester) async {
    await open(tester);
    await tap(tester, find.byTooltip('Accounts'));
    for (final message in ['Sign-in cancelled', 'Sign-in cancelled.']) {
      await signIn(tester, message);
      expect(find.text(message), findsNothing);
      expect(find.text('Add account'), findsOneWidget);
    }
    await signIn(tester, 'Sign-in cancelled by server');
    expect(find.text('Sign-in cancelled by server'), findsOneWidget);
  });

  testWidgets('offline skin read errors surface, online artwork falls back', (
    tester,
  ) async {
    await open(tester, failure: 'skin');
    await tap(tester, find.byTooltip('Accounts'));
    expect(find.text('skin unavailable'), findsOneWidget);
    expect(find.text('Artwork unavailable'), findsNothing);
    final status = await const AssetImage('assets/skins/slim/alex.png')
        .obtainCacheStatus(configuration: ImageConfiguration.empty);
    expect(status?.tracked, isTrue);
  });

  testWidgets('a failed skin save leaves the picker usable for retry', (
    tester,
  ) async {
    await open(tester, failure: 'save');
    await tap(tester, find.byTooltip('Accounts'));
    await tap(tester, find.byTooltip('Change skin'));
    await tap(tester, find.text('Ari'));
    await tap(tester, find.text('Save'));
    expect(find.text('save unavailable'), findsOneWidget);
    bridge.failure = null;
    await tap(tester, find.text('Save'));
    expect(find.text('save unavailable'), findsNothing);
    expect(find.byTooltip('Change skin'), findsOneWidget);
    expect(find.text('Save'), findsNothing);
  });
}
