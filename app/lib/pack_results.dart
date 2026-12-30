import 'dart:io';
import 'dart:math' as math;

import 'package:flutter/widgets.dart';
import 'package:font_awesome_flutter/font_awesome_flutter.dart';
import 'package:intl/intl.dart';
import 'package:prism_ui/icons/icons.dart';
import 'package:prism_ui/prism_ui.dart';

import 'edge_fade.dart';
import 'filtered_list.dart';
import 'identity.dart';
import 'menu_surface.dart';
import 'motion.dart';
import 'pack_body.dart';
import 'pack_media.dart';
import 'selection.dart';
import 'src/rust/api.dart';
import 'strings.dart';

class PackProgress extends StatelessWidget {
  const PackProgress(this.label, {super.key});
  final String label;

  @override
  Widget build(BuildContext context) => Semantics(
    liveRegion: true,
    label: label,
    child: Motion.fadesOnly(context) || context.disableAnimations
        ? Container(
            height: 4,
            decoration: BoxDecoration(
              color: context.colorScheme.secondaryContainer,
              borderRadius: AppRadius.full,
            ),
          )
        : const LinearProgressIndicator(),
  );
}

const _tagIconSize = 14.0;
const downloadGlyph = Glyph([
  GlyphPath(
    'M12 3 V15 M7 10 L12 15 L17 10 M4 15 V18 Q4 21 7 21 H17 Q20 21 20 18 V15',
    role: GlyphRole.line,
  ),
]);
const _link = Glyph([
  GlyphPath(
    'M10 14 L14 10 M13 6 L15 4 A4 4 0 0 1 21 10 L16 15 A4 4 0 0 1 10 15 M11 18 L9 20 A4 4 0 0 1 3 14 L8 9 A4 4 0 0 1 14 9',
    role: GlyphRole.line,
  ),
]);

final _counts = <String, NumberFormat>{};

String compactDownloads(BigInt count, String locale) {
  final format = _counts.putIfAbsent(
    locale,
    () => NumberFormat.compact(locale: locale)..significantDigits = 4,
  );
  // Never round up to a download milestone the project hasn't reached.
  final digits = count.toString().length;
  final unit = locale.startsWith('zh') ? 4 : 3;
  if (digits <= unit) return count.toString();
  final precision = math.max(3, (digits - 1) % unit + 1);
  final divisor = BigInt.from(10).pow(digits - precision);
  return format.format((count ~/ divisor * divisor).toInt());
}

class _Downloads extends StatelessWidget {
  const _Downloads(this.count, {this.onCard = false});
  final BigInt count;
  final bool onCard;
  @override
  Widget build(BuildContext context) {
    final colors = context.colorScheme;
    return Tooltip(
      message: t.modpacks.downloadCount(count: count),
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: onCard
              ? colors.onSurface.withValues(alpha: .075)
              : colors.surfaceContainerHighest,
          borderRadius: BorderRadius.circular(7),
        ),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 3),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            spacing: 4,
            children: [
              GlyphIcon(
                downloadGlyph,
                size: _tagIconSize,
                color: colors.onSurfaceVariant,
              ),
              Text(
                compactDownloads(
                  count,
                  LocaleSettings.currentLocale.languageCode,
                ),
                style: AppTextStyle.footnote
                    .of(context)
                    .copyWith(color: colors.onSurfaceVariant),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class PackResults extends StatelessWidget {
  const PackResults({
    super.key,
    required this.projects,
    required this.selected,
    required this.choose,
    required this.curseforge,
    required this.open,
    required this.footer,
    required this.scroll,
    required this.details,
    this.preview = false,
  });
  final Future<PackDetails> Function(String) details;
  final ScrollController scroll;
  final List<PackProject> projects;
  final PackProject selected;
  final ValueChanged<PackProject> choose;
  final bool curseforge;
  final bool preview;
  final ValueChanged<String> open;
  final Widget? footer;

  Widget _icon(PackProject item, double size, PackMedia media) => _PackIcon(
    url: item.iconUrl,
    size: size,
    curseforge: curseforge,
    media: media,
  );

  @override
  Widget build(BuildContext context) {
    final media = PackMedia(preview: preview);
    final colors = context.colorScheme;
    final titleStyle = context.listTitleStyle;
    final scale = MediaQuery.textScalerOf(context);
    final side = math.max(
      66.0,
      scale.scale(titleStyle.fontSize!) * 2.65 + scale.scale(14) * 1.45 + 6,
    );
    final list = FilteredList<PackProject>(
      scroll: scroll,
      items: projects,
      id: (item) => item.id,
      footer: footer,
      extent: side + 28,
      row: (item) {
        final active = selected.id == item.id;
        return Padding(
          padding: const EdgeInsets.only(bottom: 8),
          child: ChoiceSurface(
            shape: AppShape.all(14),
            selected: active,
            fill: colors.choiceFill(active),
            onPressed: () => choose(item),
            padding: const EdgeInsets.all(10),
            child: Row(
              spacing: 12,
              children: [
                _icon(item, side, media),
                Expanded(
                  child: Stack(
                    fit: StackFit.expand,
                    children: [
                      Column(
                        mainAxisAlignment: MainAxisAlignment.center,
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 4,
                        children: [
                          Text(
                            item.title,
                            maxLines: 2,
                            overflow: TextOverflow.ellipsis,
                            style: titleStyle.copyWith(
                              height: 1.2,
                              color: active
                                  ? colors.onPrimaryContainer
                                  : colors.onSurface,
                            ),
                          ),
                          Padding(
                            padding: EdgeInsetsDirectional.only(
                              end: scale.scale(64) + 16,
                            ),
                            child: Text(
                              item.author,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: context.listSubtitleStyle,
                            ),
                          ),
                        ],
                      ),
                      Align(
                        alignment: AlignmentDirectional.bottomEnd,
                        child: _Downloads(item.downloads, onCard: true),
                      ),
                    ],
                  ),
                ),
              ],
            ),
          ),
        );
      },
    );
    final detail = _Detail(
      key: ValueKey(selected.id),
      load: () => details(selected.id),
      builder: (data, retry) => Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.only(top: 10, bottom: 6),
            child: Row(
              spacing: 14,
              children: [
                _ProjectLink(
                  item: selected,
                  open: open,
                  child: _icon(selected, 72, media),
                ),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    spacing: 6,
                    children: [
                      MarqueeLine(
                        selected.title,
                        style: AppTextStyle.headline
                            .of(context, emphasized: true)
                            .copyWith(fontSize: 20),
                      ),
                      Row(
                        spacing: 8,
                        children: [
                          Flexible(
                            fit: FlexFit.tight,
                            child: Align(
                              alignment: Alignment.centerLeft,
                              child: _author(context),
                            ),
                          ),
                          _Downloads(selected.downloads),
                          if (data?.links.isNotEmpty == true)
                            _Links(links: data!.links, open: open),
                        ],
                      ),
                    ],
                  ),
                ),
              ],
            ),
          ),
          Expanded(
            child: FadedScroll(
              child: SingleChildScrollView(
                key: ValueKey(selected.id),
                primary: false,
                padding: const EdgeInsets.symmetric(vertical: 12),
                child: data != null && data.body.trim().isNotEmpty
                    ? PackBody(
                        body: data.body,
                        curseforge: curseforge,
                        media: media,
                        open: open,
                      )
                    : Column(
                        mainAxisSize: MainAxisSize.min,
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 12,
                        children: [
                          Text(selected.description),
                          if (retry != null)
                            TextButton(
                              onPressed: retry,
                              child: Text(t.modpacks.retryLoadingDescription),
                            )
                          else if (data == null)
                            PackProgress(t.modpacks.loadingDescription),
                        ],
                      ),
              ),
            ),
          ),
        ],
      ),
    );
    return LayoutBuilder(
      builder: (context, box) => box.maxWidth < 600
          ? Column(
              spacing: 8,
              children: [
                Expanded(child: list),
                Expanded(child: detail),
              ],
            )
          : Row(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              spacing: 20,
              children: [
                SizedBox(width: math.min(360, box.maxWidth * .47), child: list),
                Expanded(child: detail),
              ],
            ),
    );
  }

  Widget _author(BuildContext context) {
    final url = selected.authorUrl;
    final label = Text(
      selected.author,
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: context.listSubtitleStyle.copyWith(
        color: url == null ? null : context.colorScheme.primary,
      ),
    );
    if (url == null) return label;
    return Tooltip(
      message: t.modpacks.openAuthorPage,
      child: ChoiceSurface(
        shape: AppShape.sm,
        fill: const Color(0x00000000),
        padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4),
        onPressed: () => open(url),
        child: label,
      ),
    );
  }
}

class _PackIcon extends StatefulWidget {
  const _PackIcon({
    required this.url,
    required this.size,
    required this.curseforge,
    required this.media,
  });

  final String? url;
  final double size;
  final bool curseforge;
  final PackMedia media;

  @override
  State<_PackIcon> createState() => _PackIconState();
}

class _PackIconState extends State<_PackIcon> {
  Future<File?>? file;

  @override
  void initState() {
    super.initState();
    load();
  }

  @override
  void didUpdateWidget(_PackIcon oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.url != widget.url ||
        oldWidget.media.preview != widget.media.preview) {
      load();
    }
  }

  void load() {
    final url = widget.url;
    file = url == null ? null : widget.media.file(url, 'icon');
  }

  @override
  Widget build(BuildContext context) {
    Widget fallback() => Image.asset(
      widget.curseforge
          ? 'assets/icons/curseforge.png'
          : 'assets/icons/book.png',
      width: widget.size,
      height: widget.size,
      fit: BoxFit.contain,
      color: widget.curseforge ? const Color(0xfff16436) : null,
    );

    return ClipRRect(
      borderRadius: BorderRadius.circular(widget.size * .2),
      child: FutureBuilder<File?>(
        future: file,
        builder: (_, snapshot) {
          final local = snapshot.data;
          return local == null
              ? fallback()
              : Image.file(
                  local,
                  width: widget.size,
                  height: widget.size,
                  cacheWidth: 192,
                  fit: BoxFit.contain,
                  excludeFromSemantics: true,
                  errorBuilder: (_, _, _) => fallback(),
                );
        },
      ),
    );
  }
}

class _Detail extends StatefulWidget {
  const _Detail({super.key, required this.load, required this.builder});
  final Future<PackDetails> Function() load;
  final Widget Function(PackDetails?, VoidCallback?) builder;
  @override
  State<_Detail> createState() => _DetailState();
}

class _DetailState extends State<_Detail> {
  late Future<PackDetails> data = widget.load();
  @override
  Widget build(BuildContext context) => FutureBuilder(
    future: data,
    builder: (context, snapshot) => widget.builder(
      snapshot.data,
      snapshot.hasError
          ? () => setState(() {
              data = widget.load();
            })
          : null,
    ),
  );
}

class _Links extends StatelessWidget {
  const _Links({required this.links, required this.open});
  final List<PackLink> links;
  final ValueChanged<String> open;

  (FaIconData, String, String?) _display(PackLink link) {
    final host = Uri.parse(link.url).host;
    final name = link.label.trim();
    // The catalog labels the project links below explicitly; donations carry
    // the platform name (including Modrinth's generic “Other”) instead.
    return switch (name.toLowerCase()) {
      'discord' => (FontAwesomeIcons.discord, 'Discord', null),
      'issues' => (FontAwesomeIcons.bug, t.modpacks.issues, null),
      'wiki' => (FontAwesomeIcons.book, 'Wiki', null),
      'website' => (FontAwesomeIcons.globe, t.modpacks.website, null),
      'source' || 'source code' => (
        host == 'github.com' ? FontAwesomeIcons.github : FontAwesomeIcons.code,
        t.modpacks.source,
        null,
      ),
      _ => (
        FontAwesomeIcons.handHoldingHeart,
        t.modpacks.sponsor,
        switch (name.toLowerCase()) {
          '' || 'donate' || 'donation' || 'sponsor' => host,
          'other' => t.modpacks.other,
          _ => name,
        },
      ),
    };
  }

  @override
  Widget build(BuildContext context) {
    final label = t.modpacks.projectLinks;
    return Tooltip(
      message: label,
      child: ChoiceSurface(
        fill: context.colorScheme.surfaceContainerHighest,
        shape: AppShape.all(7),
        child: SizedBox.square(
          dimension: 24,
          child: Center(
            child: GlyphIcon(
              Glyphs.more,
              size: _tagIconSize,
              color: context.colorScheme.onSurfaceVariant,
            ),
          ),
        ),
        onPressed: () async {
          final target = await Navigator.of(context).push(
            SelectionMenuRoute<String>(
              instant: Motion.fadesOnly(context) || context.disableAnimations,
              barrierLabel: label,
              placement: PopupPlacement.overAnchorEnd,
              anchorOf: () {
                if (!context.mounted) return null;
                final box = context.findRenderObject()! as RenderBox;
                return box.localToGlobal(Offset.zero) & box.size;
              },
              builder: (menu) => MenuSurface(
                child: SizedBox(
                  width: 220,
                  child: SingleChildScrollView(
                    primary: false,
                    padding: const EdgeInsets.all(6),
                    child: Column(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        for (final link in links)
                          Builder(
                            builder: (context) {
                              final (icon, text, subtitle) = _display(link);
                              return ChoiceSurface(
                                shape: AppShape.md,
                                fill: const Color(0x00000000),
                                onPressed: () => Navigator.pop(menu, link.url),
                                child: ListRow(
                                  leading: FaIcon(
                                    icon,
                                    size: 18,
                                    color: context.colorScheme.onSurface,
                                  ),
                                  title: Text(
                                    text,
                                    maxLines: 1,
                                    overflow: TextOverflow.ellipsis,
                                  ),
                                  subtitle: subtitle == null
                                      ? null
                                      : Text(
                                          subtitle,
                                          maxLines: 1,
                                          overflow: TextOverflow.ellipsis,
                                        ),
                                  minHeight: subtitle == null ? 42 : 56,
                                ),
                              );
                            },
                          ),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          );
          if (context.mounted && target != null) open(target);
        },
      ),
    );
  }
}

class _ProjectLink extends StatefulWidget {
  const _ProjectLink({
    required this.item,
    required this.open,
    required this.child,
  });
  final PackProject item;
  final ValueChanged<String> open;
  final Widget child;
  @override
  State<_ProjectLink> createState() => _ProjectLinkState();
}

class _ProjectLinkState extends State<_ProjectLink> {
  bool hover = false, focused = false;
  @override
  Widget build(BuildContext context) {
    final url = widget.item.projectUrl;
    if (url == null) return widget.child;
    return Semantics(
      label: t.modpacks.openModpackPage,
      link: true,
      child: MouseRegion(
        onEnter: (_) => setState(() => hover = true),
        onExit: (_) => setState(() => hover = false),
        child: Focus(
          canRequestFocus: false,
          onFocusChange: (value) => setState(() => focused = value),
          child: PressSurface(
            shape: AppShape.all(14),
            fill: const Color(0x00000000),
            onPressed: () => widget.open(url),
            child: Stack(
              children: [
                widget.child,
                Positioned.fill(
                  child: SelectionFade(
                    visible: hover || focused,
                    child: DecoratedBox(
                      decoration: BoxDecoration(
                        color: const Color(0x88000000),
                        borderRadius: BorderRadius.circular(14),
                      ),
                      child: const Center(
                        child: GlyphIcon(
                          _link,
                          size: 26,
                          color: Color(0xffffffff),
                        ),
                      ),
                    ),
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
