import 'dart:math' as math;

import 'package:flutter/widgets.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:prism_ui/prism_ui.dart';

import 'strings.dart';

// Light and dark inks double as the solid fill for release channels.
typedef _Tone = (int, int);

const _grass = (0xff315f20, 0xffb1df91);

(String, _Tone?) _channel(String type) => switch (type.trim().toLowerCase()) {
  'release' || 'stable' => (t.modpacks.stableChannel, (0xff146744, 0xff86dfb1)),
  'beta' => (t.modpacks.betaChannel, (0xff865000, 0xffffc66c)),
  'alpha' => (t.modpacks.alphaChannel, (0xffa02e50, 0xffffafc3)),
  _ => (type.trim(), null),
};

String channelLabel(String type) => _channel(type).$1;

_Tag _loader(String name) => switch (name.toLowerCase()) {
  'fabric' => const _Tag('Fabric', (0xff675437, 0xffe8cfa8), 'fabric.png'),
  'forge' => const _Tag('Forge', (0xff244869, 0xffafd4fa), 'forge.svg'),
  'neoforge' => const _Tag('NeoForge', (
    0xff923b0c,
    0xffffb288,
  ), 'neoforge.png'),
  'quilt' => const _Tag('Quilt', (0xff702797, 0xffdfb2ff), 'quilt.svg'),
  'liteloader' => const _Tag('LiteLoader', (
    0xff165d70,
    0xff8ed9ea,
  ), 'liteloader.png'),
  'rift' => const _Tag('Rift', (0xff4e4495, 0xffc6baff)),
  'vanilla' => _Tag(t.common.vanilla, _grass, 'grass.png'),
  'minecraft' => const _Tag('Minecraft', _grass, 'grass.png'),
  'iris' => const _Tag('Iris', (0xff474c97, 0xffbfc4ff)),
  'optifine' => const _Tag('OptiFine', (0xff8f3030, 0xffffb4ac)),
  'canvas' => const _Tag('Canvas', (0xff155d59, 0xff8bdbd2)),
  _ => _Tag(name),
};

class GameTags extends StatelessWidget {
  const GameTags({
    super.key,
    required this.games,
    required this.loaders,
    this.releaseType = '',
  });

  final List<String> games;
  final List<String> loaders;
  final String releaseType;

  @override
  Widget build(BuildContext context) {
    final versions = games
        .map((v) => v.trim())
        .where((v) => v.isNotEmpty)
        .toSet();
    final seen = <String>{};
    final tags = [
      if (versions.isNotEmpty)
        _Tag(
          versions.length == 1
              ? 'Minecraft ${versions.first}'
              : 'Minecraft ${versions.first} +${versions.length - 1}',
          _grass,
          'grass.png',
        ),
      for (final name in loaders.map((v) => v.trim()))
        if (name.isNotEmpty && seen.add(name.toLowerCase())) _loader(name),
    ];
    final (label, tone) = _channel(releaseType);
    if (tags.isEmpty && label.isEmpty) {
      return const SizedBox.shrink();
    }
    final separator = Localizations.localeOf(context).languageCode == 'zh'
        ? '、'
        : ', ';
    final message = [
      if (versions.isNotEmpty) 'Minecraft ${versions.join(separator)}',
      if (seen.isNotEmpty)
        tags
            .skip(versions.isEmpty ? 0 : 1)
            .map((tag) => tag.label)
            .join(separator),
      if (label.isNotEmpty) label,
    ].join('\n');
    final channel = label.isEmpty ? null : _Tag.channel(label, tone);
    return Tooltip(
      message: message,
      child: SizedBox(
        height: 22,
        child: LayoutBuilder(
          builder: (context, box) => _fit(context, box.maxWidth, tags, channel),
        ),
      ),
    );
  }

  Widget _fit(
    BuildContext context,
    double width,
    List<_Tag> tags,
    _Tag? channel,
  ) {
    const gap = 4.0;
    final row = <Widget>[];
    // Reserve the channel first, then fit whole tags and a count for the rest.
    var space = width;
    if (channel != null) space -= channel.width(context) + gap;
    // The grass block already identifies Minecraft. Drop the redundant prefix
    // before hiding a loader or truncating the actual version number.
    final compact =
        tags.isNotEmpty &&
        tags.first.label.startsWith('Minecraft ') &&
        tags.first.icon == 'grass.png' &&
        tags.fold<double>(-gap, (sum, tag) => sum + tag.width(context) + gap) >
            space;
    for (var i = 0; i < tags.length; i++) {
      final tag = i == 0 && compact
          ? _Tag(
              tags.first.label.substring('Minecraft '.length),
              _grass,
              'grass.png',
            )
          : tags[i];
      final more = tags.length - i - 1;
      final room = more == 0
          ? space
          : space - gap - TonalChip.widthOf(context, '+$more');
      final natural = tag.width(context);
      if (natural <= room) {
        row.add(tag);
        space -= natural + gap;
        continue;
      }
      // Leave room for an icon and readable text, or just show the count.
      if (room >= 58) {
        row.add(SizedBox(width: room, child: tag));
        if (more > 0) row.add(_Tag('+$more'));
      } else {
        final count = _Tag('+${more + 1}');
        if (count.width(context) <= space || (row.isEmpty && channel == null)) {
          row.add(count);
        }
      }
      break;
    }
    if (channel != null) row.add(channel);
    return FittedBox(
      fit: BoxFit.scaleDown,
      alignment: AlignmentDirectional.centerStart,
      child: Row(mainAxisSize: MainAxisSize.min, spacing: gap, children: row),
    );
  }
}

class _Tag extends StatelessWidget {
  const _Tag(this.label, [this.tone, this.icon]) : prominent = false;
  const _Tag.channel(this.label, this.tone) : prominent = true, icon = null;

  final String label;
  final _Tone? tone;
  final String? icon;
  final bool prominent;

  // Provider-defined channels can be arbitrarily long.
  double get _limit => prominent && tone == null ? 144 : double.infinity;

  double width(BuildContext context) => math.min(
    _limit,
    TonalChip.widthOf(context, label) + (icon == null ? 0 : 18),
  );

  @override
  Widget build(BuildContext context) {
    final colors = context.colorScheme;
    final dark = colors.brightness == Brightness.dark;
    final ink = tone == null
        ? colors.onSurface
        : Color(dark ? tone!.$2 : tone!.$1);
    final asset = icon;
    return DecoratedBox(
      decoration: ShapeDecoration(
        shape: AppShape.sm,
        color: prominent
            ? ink
            : Color.alphaBlend(ink.withValues(alpha: .13), colors.surface),
      ),
      child: ConstrainedBox(
        constraints: BoxConstraints(
          minHeight: 22,
          maxHeight: 22,
          maxWidth: _limit,
        ),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 6),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            spacing: 4,
            children: [
              if (asset != null)
                if (asset.endsWith('.svg'))
                  SvgPicture.asset(
                    'assets/icons/$asset',
                    width: 14,
                    height: 14,
                    excludeFromSemantics: true,
                  )
                else
                  Image.asset(
                    'assets/icons/$asset',
                    width: 14,
                    height: 14,
                    filterQuality: FilterQuality.medium,
                    excludeFromSemantics: true,
                  ),
              Flexible(
                child: Text(
                  label,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: AppTextStyle.caption1
                      .of(context, emphasized: true)
                      .copyWith(color: prominent ? colors.surface : ink),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
