import 'package:dimensions/game_tags.dart';
import 'package:dimensions/strings.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:prism_ui/prism_ui.dart';

Widget _shell(
  GameTags tags, {
  double width = 1100,
  double scale = 1,
  Brightness brightness = Brightness.light,
}) => PrismApp(
  localizationsDelegates: const [PrismStrings()],
  theme: ThemeData(brightness: brightness),
  textScale: scale,
  home: Center(
    child: SizedBox(width: width, child: tags),
  ),
);

void main() {
  setUp(() => LocaleSettings.setLocaleSync(AppLocale.en));
  tearDown(() => LocaleSettings.setLocaleSync(AppLocale.en));

  test('channel labels follow the UI language without guessing a release', () {
    expect(channelLabel(' RELEASE '), 'Release');
    expect(channelLabel('beta'), 'Beta');
    expect(channelLabel('Alpha'), 'Alpha');
    expect(channelLabel(''), isEmpty);
    expect(channelLabel('Nightly'), 'Nightly');
    applyLanguage('zh');
    expect(channelLabel('release'), '正式版');
    expect(channelLabel('beta'), 'Beta');
    expect(channelLabel('alpha'), 'Alpha');
  });

  for (final brightness in Brightness.values) {
    testWidgets('loader names, icons and contrast in $brightness', (
      tester,
    ) async {
      await tester.binding.setSurfaceSize(const Size(1200, 600));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      await tester.pumpWidget(
        _shell(
          const GameTags(
            games: ['1.21.1'],
            loaders: [
              'fabric',
              ' FABRIC ',
              'Forge',
              'neoforge',
              'QUILT',
              'liteloader',
            ],
            releaseType: 'release',
          ),
          brightness: brightness,
        ),
      );
      await tester.pumpAndSettle();
      expect(find.byType(SvgPicture), findsNWidgets(2));
      expect(
        find.image(const AssetImage('assets/icons/grass.png')),
        findsOneWidget,
      );
      final inks = <Color>{};
      for (final label in [
        'Minecraft 1.21.1',
        'Fabric',
        'Forge',
        'NeoForge',
        'Quilt',
        'LiteLoader',
        'Release',
      ]) {
        final text = find.text(label);
        expect(text, findsOneWidget);
        final ink = tester.widget<Text>(text).style!.color!;
        final decoration =
            tester
                    .element(text)
                    .findAncestorWidgetOfExactType<DecoratedBox>()!
                    .decoration
                as ShapeDecoration;
        final fg = ink.computeLuminance() + .05;
        final bg = decoration.color!.computeLuminance() + .05;
        expect(
          fg > bg ? fg / bg : bg / fg,
          greaterThanOrEqualTo(4.5),
          reason: label,
        );
        expect(inks.add(ink), isTrue, reason: label);
      }
    });
  }

  testWidgets('a typical release displays the full Minecraft label', (
    tester,
  ) async {
    await tester.pumpWidget(
      _shell(
        const GameTags(
          games: ['26.4.1'],
          loaders: ['Fabric'],
          releaseType: 'release',
        ),
        width: 480,
      ),
    );
    expect(find.text('Minecraft 26.4.1'), findsOneWidget);
    expect(find.text('Fabric'), findsOneWidget);
    expect(find.text('Release'), findsOneWidget);
  });

  testWidgets('narrow rows retain the channel and full compatibility tooltip', (
    tester,
  ) async {
    const tags = GameTags(
      games: ['1.21.1', '1.20.4', '1.20.1', '1.21.1'],
      loaders: ['neoforge', 'forge', 'fabric', 'quilt', 'Custom Loader'],
      releaseType: 'beta',
    );
    const message =
        'Minecraft 1.21.1, 1.20.4, 1.20.1\nNeoForge, Forge, Fabric, Quilt, Custom Loader\nBeta';
    await tester.binding.setSurfaceSize(const Size(1200, 600));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    await tester.pumpWidget(_shell(tags));
    expect(find.text('Minecraft 1.21.1 +2'), findsOneWidget);
    expect(find.text('Custom Loader'), findsOneWidget);
    await tester.pumpWidget(_shell(tags, width: 260));
    expect(find.text('1.21.1 +2'), findsOneWidget);
    for (final width in [200.0, 100.0, 32.0]) {
      await tester.pumpWidget(_shell(tags, width: width, scale: 1.3));
      expect(tester.takeException(), isNull);
      final bounds = tester.getRect(find.byType(GameTags));
      expect(bounds.height, 22);
      final beta = find.text('Beta');
      expect(beta.hitTestable(), findsOneWidget);
      expect(bounds.contains(tester.getCenter(beta)), isTrue);
      expect(find.byTooltip(message), findsOneWidget);
    }
    await tester.longPress(find.byType(GameTags));
    await tester.pumpAndSettle();
    expect(find.text(message), findsOneWidget);
  });

  testWidgets('missing metadata does not invent a loader or channel', (
    tester,
  ) async {
    await tester.pumpWidget(_shell(const GameTags(games: [], loaders: ['  '])));
    expect(tester.getSize(find.byType(GameTags)).height, 0);
    await tester.pumpWidget(
      _shell(const GameTags(games: [], loaders: [], releaseType: 'alpha')),
    );
    expect(find.text('Alpha'), findsOneWidget);
    await tester.pumpWidget(
      _shell(const GameTags(games: [], loaders: ['FutureLoader'])),
    );
    expect(find.text('FutureLoader'), findsOneWidget);
    expect(find.text('Release'), findsNothing);
  });
}
