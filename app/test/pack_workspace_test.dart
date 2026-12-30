import 'dart:async';

import 'package:dimensions/download_cards.dart';
import 'package:dimensions/group_combo.dart';
import 'package:dimensions/home.dart';
import 'package:dimensions/identity.dart';
import 'package:dimensions/main.dart' show Workspace;
import 'package:dimensions/src/rust/api.dart';
import 'package:dimensions/src/rust/frb_generated.dart';
import 'package:dimensions/strings.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:prism_ui/prism_ui.dart';

const _archive = '/test/sky.mrpack';
const _optional = 'mods/compass.jar';
const _installed = Instance(
  id: 'test-instance',
  name: 'My Sky',
  version: '1.21.1',
  loader: 'Fabric',
  archived: false,
  pinned: false,
  memoryMb: 2048,
  lastPlayed: 0,
);

class _Bridge extends Fake implements RustLibApi {
  @override
  Future<void> crateApiRecoverBranches({required bool preview}) async {}

  @override
  Future<ContinueTarget?> crateApiContinueTarget({
    required bool preview,
  }) async => null;

  bool failFirstReleaseLoad = false;
  bool failFirstDownload = false;
  int searches = 0, releases = 0, downloads = 0, inspections = 0, lists = 0;
  final attempts = <StreamController<PackEvent>>[];
  List<Instance> instances = const [];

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
        motion: 'off',
        memoryMb: 2048,
        javaRuntimes: [],
        games: '',
      );

  @override
  Future<List<SessionProbe>> crateApiSessionProbes({
    required List<TrackedSession> tracked,
    required bool preview,
  }) async => const [];

  @override
  Future<List<Instance>> crateApiListInstances({required bool preview}) async {
    lists++;
    return instances;
  }

  @override
  Future<List<Profile>> crateApiAccountsList({required bool preview}) async =>
      const [];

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
  Future<List<String>> crateApiPanorama({
    required String version,
    required bool preview,
  }) async => const [];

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
  }) async {
    searches++;
    expect(curseforge, isFalse);
    expect(releaseTypes, isEmpty);
    expect(offset, searches == 1 ? 0 : 30);
    if (searches == 1) {
      return const PackPage(projects: [], nextOffset: 30);
    }
    return PackPage(
      projects: [
        PackProject(
          id: 'test-project',
          title: 'Sky',
          description: 'Sky islands',
          author: 'Test',
          downloads: BigInt.one,
        ),
      ],
    );
  }

  @override
  Future<PackDetails> crateApiModpackDetails({
    required bool preview,
    required bool curseforge,
    required String project,
  }) async => const PackDetails(body: 'Explore the islands.', links: []);

  @override
  Future<List<PackRelease>> crateApiPackReleases({
    required String project,
    bool? preview,
  }) async {
    releases++;
    expect(project, 'test-project');
    if (failFirstReleaseLoad && releases == 1) throw 'Versions unavailable';
    return const [
      PackRelease(
        id: 'test-stable',
        releaseType: 'release',
        name: 'Sky One',
        number: '1',
        games: ['1.21.1'],
        loaders: ['fabric'],
      ),
      PackRelease(
        id: 'test-beta',
        releaseType: 'beta',
        name: 'Sky Two',
        number: '2',
        games: ['1.21.1'],
        loaders: ['fabric'],
      ),
    ];
  }

  @override
  Stream<PackEvent> crateApiFetchPack({
    required bool preview,
    required String project,
    required String version,
  }) async* {
    downloads++;
    expect((project, version), ('test-project', 'test-beta'));
    if (failFirstDownload && downloads == 1) throw 'Download interrupted';
    yield PackEvent(
      operationId: 'archive-$downloads',
      published: true,
      archive: _archive,
      fileDone: 0,
      fileTotal: 0,
      done: 0,
      total: 0,
    );
  }

  @override
  Future<PackReview> crateApiInspectPack({required String path}) async {
    inspections++;
    expect(path, _archive);
    return const PackReview(
      name: 'Sky Two',
      digest: 'test-reviewed-digest',
      version: '1.21.1',
      loader: 'Fabric',
      requiredFiles: ['mods/islands.jar'],
      optional: [_optional],
      overrides: [],
    );
  }

  @override
  Stream<PackEvent> crateApiInstallPack({
    required bool preview,
    required String path,
    required String digest,
    required String name,
    required List<String> selected,
    String? icon,
    String? group,
  }) {
    expect((path, digest), (_archive, 'test-reviewed-digest'));
    expect((name, group, icon), (_installed.name, 'Adventures', 'grass'));
    expect(selected, [_optional]);
    final attempt = StreamController<PackEvent>();
    attempts.add(attempt);
    return attempt.stream;
  }
}

Future<void> _openVersions(
  WidgetTester tester,
  _Bridge bridge, {
  bool disabled = false,
}) async {
  RustLib.initMock(api: bridge);
  addTearDown(RustLib.dispose);
  await tester.binding.setSurfaceSize(const Size(1200, 900));
  addTearDown(() => tester.binding.setSurfaceSize(null));
  tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
    const MethodChannel('dev.krlite.dimensions/icon'),
    (_) async => true,
  );
  await tester.pumpWidget(
    PrismApp(
      localizationsDelegates: const [PrismStrings()],
      builder: (context, child) => MediaQuery(
        data: MediaQuery.of(context).copyWith(disableAnimations: disabled),
        child: ViewScope(
          size: MediaQuery.sizeOf(context),
          isMobile: false,
          child: child!,
        ),
      ),
      home: const Workspace(),
    ),
  );
  await tester.pumpAndSettle();
  await tester.tap(find.text(t.common.newInstance));
  await tester.pumpAndSettle();
  await tester.tap(find.text('Modrinth'));
  await tester.pumpAndSettle();
  await tester.tap(find.text(t.modpacks.chooseVersion));
  await tester.pumpAndSettle();
}

void main() {
  testWidgets(
    'channel changes preserve version retries but discard excluded downloads',
    (tester) async {
      final bridge = _Bridge()
        ..failFirstReleaseLoad = true
        ..failFirstDownload = true;
      await _openVersions(tester, bridge);
      Future<void> tap(Finder target) async {
        await tester.tap(target);
        await tester.pumpAndSettle();
      }

      Future<void> channel(String current, String next) async {
        await tap(
          find.descendant(
            of: find.byType(CreationActions),
            matching: find.text(current),
          ),
        );
        await tap(
          find.descendant(
            of: find.byType(PopupMenu),
            matching: find.text(next),
          ),
        );
      }

      final failure = find.text('Versions unavailable');
      expect(failure, findsOneWidget);
      await channel(t.modpacks.allChannels, t.modpacks.betaChannel);
      expect(failure, findsOneWidget);
      expect(find.text(t.modpacks.noVersionsAvailable), findsNothing);
      await tap(find.byTooltip(t.modpacks.dismissNotice));
      expect(failure, findsNothing);
      await tap(find.text(t.common.retry));
      expect(bridge.releases, 2);
      expect(find.text('Sky One'), findsNothing);
      await tap(find.text('Sky Two'));
      await tap(find.text(t.modpacks.download));
      expect(find.text('Download interrupted'), findsOneWidget);
      await channel(t.modpacks.betaChannel, t.modpacks.allChannels);
      expect(find.text('Download interrupted'), findsOneWidget);
      await channel(t.modpacks.allChannels, t.modpacks.stableChannel);
      expect(find.text('Download interrupted'), findsNothing);
      expect(find.text(t.common.retry), findsNothing);
      expect(find.text('Sky Two'), findsNothing);
      expect(find.text('Sky One'), findsOneWidget);
      expect(
        tester
            .widget<FilledButton>(
              find.widgetWithText(FilledButton, t.modpacks.download),
            )
            .onPressed,
        isNull,
      );
    },
  );

  for (final disabled in [false, true]) {
    testWidgets(
      'Workspace keeps a reviewed Modrinth install through dismissal and retry (motion disabled: $disabled)',
      (tester) async {
        final bridge = _Bridge();
        await _openVersions(tester, bridge, disabled: disabled);
        Future<void> tap(Finder target) async {
          await tester.tap(target);
          await tester.pumpAndSettle();
        }

        await tap(find.text('Sky One'));
        await tap(find.text(t.modpacks.allChannels));
        await tap(
          find.descendant(
            of: find.byType(PopupMenu),
            matching: find.text(t.modpacks.betaChannel),
          ),
        );
        expect(find.text('Sky One'), findsNothing);
        expect((bridge.searches, bridge.releases), (2, 1));
        await tap(find.text('Sky Two'));
        await tap(find.text(t.modpacks.download));
        expect(bridge.attempts, isEmpty);

        final name = find.text('Sky Two');
        await tester.enterText(name, _installed.name);
        await tester.enterText(find.byType(GroupCombo), 'Adventures');
        final optional = find.text(_optional);
        await tester.ensureVisible(optional);
        await tester.pumpAndSettle();
        await tap(optional);
        await tap(find.text(t.modpacks.download));
        expect(find.byType(CreationSheet, skipOffstage: false), findsNothing);
        final first = bridge.attempts.single;
        expect(first.hasListener, isTrue);

        Future<void> checkDrawer(StreamController<PackEvent> attempt) async {
          final operationId = 'install-${bridge.attempts.indexOf(attempt) + 1}';
          attempt.add(
            PackEvent(
              operationId: operationId,
              file: _optional,
              fileDone: 10,
              fileTotal: 20,
              done: 1,
              total: 2,
            ),
          );
          await tester.pump();
          await tap(find.byTooltip(t.navigation.downloads));
          expect(find.byType(PackDownloads), findsOneWidget);
          expect(find.text(_installed.name), findsOneWidget);
          expect(find.text(_optional), findsOneWidget);
          await tester.sendKeyEvent(LogicalKeyboardKey.escape);
          await tester.pumpAndSettle();
          expect(find.byType(PackDownloads), findsNothing);
          expect(attempt.hasListener, isTrue);
        }

        await checkDrawer(first);
        first.addError('Transfer interrupted');
        await first.close();
        await tester.pumpAndSettle();
        final failure = find.text('My Sky: Transfer interrupted');
        final workspace = find.byType(Workspace);
        expect(
          find.descendant(of: workspace, matching: failure),
          findsOneWidget,
        );
        expect(
          tester.getCenter(failure).dy,
          greaterThan(tester.getSize(workspace).height * .9),
        );
        expect(find.byType(CreationSheet), findsNothing);
        await tap(find.text(t.common.retry));
        expect(failure, findsNothing);
        expect(bridge.attempts, hasLength(2));
        expect((bridge.downloads, bridge.inspections), (1, 1));
        final retry = bridge.attempts.last;
        await checkDrawer(retry);
        expect(bridge.lists, 1);

        bridge.instances = const [_installed];
        retry.add(
          const PackEvent(
            operationId: 'install-2',
            fileDone: 20,
            fileTotal: 20,
            done: 2,
            total: 2,
            instance: _installed,
            published: true,
          ),
        );
        await retry.close();
        await tester.pumpAndSettle();
        expect(bridge.lists, 2);
        expect(find.widgetWithText(Home, _installed.name), findsOneWidget);
        expect(failure, findsNothing);
      },
    );
  }
}
