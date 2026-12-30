import 'dart:async';

import 'package:dimensions/app_theme.dart';
import 'package:dimensions/main.dart' show Workspace;
import 'package:dimensions/src/rust/api.dart';
import 'package:dimensions/src/rust/frb_generated.dart';
import 'package:dimensions/strings.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:prism_ui/prism_ui.dart';

import 'ply_checkpoint.dart';

const source = Instance(
  id: 'source',
  name: 'Valley',
  version: '26.3',
  loader: 'Vanilla',
  archived: false,
  pinned: true,
  memoryMb: 2048,
  lastPlayed: 0,
);

class _Bridge extends Fake implements RustLibApi {
  @override
  Future<void> crateApiRecoverBranches({required bool preview}) async {}

  final instances = [source];
  List<String>? selection;
  String? returned;
  final launches = <String>[];
  final events = StreamController<Progress>();
  Completer<void>? beforeId;
  final cancelled = <String>[];
  bool missing = false, archived = false, comparisonFailure = false;
  int comparisons = 0;

  @override
  Future<bool> crateApiCancelOperation({
    required bool preview,
    required String operationId,
  }) async {
    cancelled.add(operationId);
    return true;
  }

  @override
  Stream<Progress> crateApiLaunch({
    String? navigation,
    required String id,
    required bool preview,
    String? account,
    required bool demo,
    required bool offline,
    required bool repair,
    required bool mirror,
    String? server,
    String? worldId,
  }) {
    launches.add(id);
    return events.stream;
  }

  @override
  Future<SessionReport> crateApiSessionLog({
    required bool preview,
    required String id,
  }) async =>
      const SessionReport(text: '', culprit: -1, issues: [], advice: '');
  @override
  Future<BranchFamily> crateApiBranchFamily({
    required bool preview,
    required String id,
  }) async {
    if (id == source.id) {
      return BranchFamily(
        siblings: const [],
        children: [
          BranchMember(
            id: 'another',
            name: instances.last.name,
            archived: false,
          ),
          BranchMember(id: 'child', name: instances.last.name, archived: false),
        ],
      );
    }
    expect(id, 'child');
    return BranchFamily(
      origin: BranchOrigin(
        id: source.id,
        createdName: 'At creation',
        currentName: missing ? null : source.name,
        archived: archived,
      ),
      siblings: const [
        BranchMember(id: 'sibling', name: 'Old branch', archived: true),
      ],
      children: const [],
    );
  }

  @override
  Future<BranchComparison> crateApiBranchComparison({
    required bool preview,
    required String id,
  }) async {
    expect(id, 'child');
    comparisons++;
    if (comparisonFailure) throw 'unverified';
    if (comparisons > 1) {
      return const BranchComparison(
        versionBefore: '26.3',
        versionNow: '26.3',
        loaderBefore: 'Vanilla',
        loaderNow: 'Vanilla',
        pending: false,
        mods: [],
        configs: [],
      );
    }
    return const BranchComparison(
      versionBefore: '26.2',
      versionNow: '26.3',
      loaderBefore: 'Vanilla',
      loaderNow: 'Fabric 0.19',
      pending: true,
      mods: [
        BranchChange(
          path: 'mods/Test.jar',
          kind: BranchChangeKind.changed,
          beforeEnabled: false,
          afterEnabled: true,
        ),
      ],
      configs: [
        BranchChange(path: 'config/render.toml', kind: BranchChangeKind.added),
      ],
    );
  }

  @override
  Future<BranchReview> crateApiBranchReview({
    required bool preview,
    required String sourceId,
  }) async {
    expect(sourceId, source.id);
    return BranchReview(
      operationId: 'review',
      confirmation: 'bound',
      sourceName: source.name,
      version: source.version,
      loader: 'Vanilla',
      bytes: BigInt.from(1024),
      worlds: [
        BranchWorld(
          trial: true,
          id: 'valley',
          name: 'River',
          folder: 'River',
          bytes: BigInt.from(4096),
        ),
        BranchWorld(
          trial: false,
          id: 'old',
          name: 'Lake',
          folder: 'Lake',
          bytes: BigInt.from(8192),
        ),
      ],
    );
  }

  @override
  Stream<BranchEvent> crateApiCreateBranch({
    required bool preview,
    required String sourceId,
    required String operationId,
    required String confirmation,
    required String name,
    required List<String> worldIds,
  }) async* {
    expect(
      (operationId, sourceId, confirmation),
      ('review', source.id, 'bound'),
    );
    selection = worldIds;
    if (beforeId != null) await beforeId!.future;
    yield const BranchEvent(cancelId: 'attempt');
    if (cancelled.isNotEmpty) {
      yield const BranchEvent(
        cancelId: 'attempt',
        failure: OperationFailure(
          category: 'cancelled',
          stage: 'branch',
          message: 'Cancelled',
        ),
      );
      return;
    }
    final child = Instance(
      id: 'child',
      name: name,
      version: '26.3',
      loader: 'Vanilla',
      archived: false,
      pinned: false,
      memoryMb: 2048,
      lastPlayed: 0,
      sourceId: source.id,
      sourceName: source.name,
    );
    instances.add(child);
    yield BranchEvent(cancelId: 'attempt', instance: child);
  }

  @override
  Future<Instance?> crateApiBranchSource({
    required bool preview,
    required String id,
  }) async {
    returned = id;
    return source;
  }

  @override
  Future<AppSettings> crateApiSettingsGet({required bool preview}) async =>
      const AppSettings(
        accent: 'purple',
        customHue: 261,
        appIcon: 'obsidian',
        darkAppIcon: 'obsidian',
        useDarkAppIcon: false,
        appearance: 'system',
        language: 'system',
        motion: 'off',
        memoryMb: 2048,
        javaRuntimes: [],
        games: '',
      );
  @override
  Future<List<SessionProbe>> crateApiSessionProbes({
    required bool preview,
    required List<TrackedSession> tracked,
  }) async => [];
  @override
  Future<List<Instance>> crateApiListInstances({required bool preview}) async =>
      List.of(instances);
  @override
  Future<List<InstanceLayout>> crateApiInstanceLayouts({
    required bool preview,
  }) async => [
    for (final row in instances)
      InstanceLayout(
        id: row.id,
        icon: 'grass',
        template: false,
        group: row.id == source.id ? 'Original' : 'Sandbox',
      ),
  ];
  @override
  Future<List<String>> crateApiInstanceGroups({required bool preview}) async =>
      ['Original', if (instances.length > 1) 'Sandbox'];
  @override
  Future<List<Profile>> crateApiAccountsList({required bool preview}) async =>
      [];
  @override
  Future<bool> crateApiMirrorEnabled({required bool preview}) async => false;
  @override
  Future<ContinueTarget?> crateApiContinueTarget({
    required bool preview,
  }) async => null;
  @override
  Future<List<String>> crateApiPanorama({
    required bool preview,
    required String version,
  }) async => [];
}

void main() {
  for (final locale in [AppLocale.en, AppLocale.zh]) {
    for (final theme in [ThemeMode.light, ThemeMode.dark]) {
      for (final size in [const Size(800, 600), const Size(1200, 900)]) {
        final viewport = '${size.width.toInt()}x${size.height.toInt()}';
        testWidgets('Branch ${locale.languageCode} ${theme.name} $viewport', (
          tester,
        ) async {
          final bridge = _Bridge();
          RustLib.initMock(api: bridge);
          addTearDown(RustLib.dispose);
          LocaleSettings.setLocaleSync(locale);
          addTearDown(() => LocaleSettings.setLocaleSync(AppLocale.en));
          tester.view.physicalSize = size;
          tester.view.devicePixelRatio = 1;
          addTearDown(tester.view.resetPhysicalSize);
          addTearDown(tester.view.resetDevicePixelRatio);
          tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
            const MethodChannel('dev.krlite.dimensions/icon'),
            (_) async => true,
          );
          await tester.pumpWidget(
            PrismApp(
              locale: locale.flutterLocale,
              theme: appTheme(Brightness.light),
              darkTheme: appTheme(Brightness.dark),
              themeMode: theme,
              debugShowCheckedModeBanner: false,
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
          Future<void> tap(Finder found) async {
            await tester.tap(found);
            await tester.pump();
            // Dialogs keep the workspace busy indicator or field caret running.
            await tester.pump(const Duration(milliseconds: 550));
            await tester.pump();
            if (find.byType(AlertDialog).evaluate().isEmpty) {
              await tester.pumpAndSettle();
            } else {
              await tester.pump(const Duration(milliseconds: 450));
              await tester.pump();
            }
          }

          await tap(
            find.widgetWithText(ConnectedButton, t.navigation.instanceLibrary),
          );
          await tap(find.text(source.name).hitTestable().first);
          final more = find.text(t.common.more);
          final footer = tester.getRect(more);
          final folder = tester.getRect(find.text(t.common.openFolder));
          void verifyFooter() {
            expect(tester.getRect(more), footer);
            expect(tester.getRect(find.text(t.common.openFolder)), folder);
            expect(more.hitTestable(), findsOneWidget);
            expect(
              find.text(t.common.openFolder).hitTestable(),
              findsOneWidget,
            );
          }

          final settings = find
              .descendant(
                of: find.byType(ListView),
                matching: find.byType(Scrollable),
              )
              .first;
          ScrollPosition position() =>
              tester.state<ScrollableState>(settings).position;
          final narrow = size.width == 800;
          if (narrow) {
            expect(position().pixels, 0);
            await plyCheckpoint('source-top');
            await tester.drag(settings, const Offset(0, -520));
            await tester.pumpAndSettle();
            verifyFooter();
            expect(position().pixels, greaterThan(0));
            expect(position().pixels, position().maxScrollExtent);
            expect(
              find.text(t.library.reviewRecovery).hitTestable(),
              findsOneWidget,
            );
            await plyCheckpoint('source-bottom');
          }
          final sourceOffset = position().pixels;
          Future<void> openMore({bool capture = false}) async {
            expect(more.hitTestable(), findsOneWidget);
            if (capture) await plyCheckpoint('instance');
            await tap(more);
          }

          await openMore(capture: true);
          expect(find.text(t.library.duplicateInstance), findsOneWidget);
          await plyCheckpoint('menu');
          expect(find.text(t.branches.family), findsNothing);
          expect(find.text(t.branches.goBack), findsNothing);
          await tap(find.text(t.branches.create));
          expect(find.text('River'), findsOneWidget);
          expect(find.text(t.branches.size(size: '1.0 KiB')), findsOneWidget);
          await plyCheckpoint('review');
          await tap(find.text('River'));
          expect(find.text(t.branches.size(size: '5.0 KiB')), findsOneWidget);
          await plyCheckpoint('selected');
          if (size.width == 1200 && theme == ThemeMode.dark) {
            bridge.beforeId = Completer<void>();
            await tap(find.text(t.creation.create));
            await tap(find.text(t.common.cancel));
            expect(bridge.cancelled, isEmpty);
            bridge.beforeId!.complete();
            await tester.pumpAndSettle();
            expect(bridge.cancelled, ['attempt']);
            expect(bridge.instances, [source]);
            expect(find.byType(AlertDialog), findsNothing);
            bridge.beforeId = null;
            bridge.cancelled.clear();
            await tap(more);
            await tap(find.text(t.branches.create));
            await tap(find.text('River'));
          }
          if (theme == ThemeMode.light) await tap(find.text('River'));
          await tap(find.text(t.creation.create));
          expect(
            bridge.selection,
            theme == ThemeMode.dark ? ['valley'] : isEmpty,
          );
          expect(find.byType(AlertDialog), findsNothing);
          final name = t.branches.name(source: source.name);
          expect(find.text(name), findsWidgets);
          expect(find.text('Sandbox'), findsOneWidget);
          expect(find.text('Original'), findsOneWidget);
          verifyFooter();
          expect(position().pixels, 0);
          if (narrow) await plyCheckpoint('branch-selected');
          await openMore();
          await plyCheckpoint('return');
          await tap(find.text(t.branches.family));
          expect(find.text('Old branch'), findsOneWidget);
          expect(bridge.comparisons, 0);
          await plyCheckpoint('family');
          await tap(find.text(t.branches.compare));
          expect(find.text('Minecraft 26.2 → 26.3'), findsOneWidget);
          expect(find.text('Vanilla → Fabric 0.19'), findsOneWidget);
          expect(find.text('mods/Test.jar'), findsOneWidget);
          expect(
            find.text(
              [
                t.branches.changed,
                t.branches.enabled,
              ].join(t.common.listSeparator),
            ),
            findsOneWidget,
          );
          expect(find.text('config/render.toml'), findsOneWidget);
          expect(find.text(t.branches.pending), findsOneWidget);
          await plyCheckpoint('changes');
          await tap(find.text(t.common.close));
          await tap(more);
          await tap(find.text(t.branches.goBack));
          expect(bridge.returned, 'child');
          expect(bridge.launches, isEmpty);
          expect(find.text(source.name), findsWidgets);
          verifyFooter();
          expect(position().pixels, closeTo(sourceOffset, .01));
          if (narrow) {
            await plyCheckpoint('source-returned');
            // A smaller scroll range must clamp the restored offset, not
            // leave empty space between the last action and the footer.
            tester.view.physicalSize = const Size(800, 700);
            await tester.pumpAndSettle();
            expect(position().maxScrollExtent, lessThan(sourceOffset));
            expect(position().pixels, position().maxScrollExtent);
            expect(
              find.text(t.library.reviewRecovery).hitTestable(),
              findsOneWidget,
            );
            tester.view.physicalSize = size;
            await tester.pumpAndSettle();
            verifyFooter();
          }
          await openMore();
          await tap(find.text(t.branches.family));
          expect(find.text(t.branches.compare), findsNothing);
          expect(find.text('another'), findsOneWidget);
          await tap(find.text('child').hitTestable());
          await tester.pumpAndSettle();
          expect(find.text(name), findsWidgets);
          if (size.width == 800) {
            bridge.missing = theme == ThemeMode.light;
            bridge.archived = !bridge.missing;
            bridge.comparisonFailure = true;
            await openMore();
            await tap(find.text(t.branches.family));
            expect(
              find.text(
                bridge.missing ? t.branches.unavailable : t.library.archived,
              ),
              findsWidgets,
            );
            await tap(find.text(t.branches.compare));
            expect(find.text(t.branches.unverified), findsOneWidget);
            bridge.comparisonFailure = false;
            await tap(find.text(t.common.retry));
            expect(find.text(t.branches.unchanged), findsOneWidget);
            expect(find.text(t.branches.pending), findsNothing);
            await tap(find.text(t.common.close));
          }
          if (size.width == 1200 && theme == ThemeMode.light) {
            await tap(find.byTooltip(t.library.launchOptions));
            await tester.tap(find.text(t.library.playDemo).hitTestable().last);
            await tester.pump();
            await tester.pump(const Duration(milliseconds: 600));
            expect(bridge.launches, ['child']);
            await tester.pumpWidget(const SizedBox.shrink());
            await bridge.events.close();
          }
        });
      }
    }
  }
}
