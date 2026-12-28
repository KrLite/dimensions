import 'dart:math' as math;

import 'package:auto_scroll_text/auto_scroll_text.dart';
import 'package:flutter/widgets.dart';
import 'package:font_awesome_flutter/font_awesome_flutter.dart';
import 'package:intl/intl.dart';
import 'package:prism_ui/icons/icons.dart';
import 'package:prism_ui/prism_ui.dart';

import 'filtered_list.dart';
import 'identity.dart';
import 'pack_body.dart';
import 'selection.dart';
import 'src/rust/api.dart';
import 'strings.dart';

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
  const _Downloads(this.count);
  final BigInt count;
  @override
  Widget build(BuildContext context) {
    final colors = context.colorScheme;
    return Tooltip(
      message: tr('$count downloads', '下载 $count 次'),
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: colors.surfaceContainerHighest,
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
                size: 14,
                color: colors.onSurfaceVariant,
              ),
              Text(
                compactDownloads(count, tr('en', 'zh')),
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
  });
  final Future<PackDetails> Function(String) details;
  final ScrollController scroll;
  final List<PackProject> projects;
  final PackProject selected;
  final ValueChanged<PackProject> choose;
  final bool curseforge;
  final ValueChanged<String> open;
  final Widget? footer;

  Widget _icon(PackProject item, double size) {
    final url = item.iconUrl;
    Widget fallback() => Image.asset(
      curseforge ? 'assets/icons/curseforge.png' : 'assets/icons/book.png',
      width: size,
      height: size,
      fit: BoxFit.contain,
      color: curseforge ? const Color(0xfff16436) : null,
    );
    return ClipRRect(
      borderRadius: BorderRadius.circular(size * .2),
      child: url == null
          ? fallback()
          : Image.network(
              url,
              width: size,
              height: size,
              cacheWidth: 192,
              fit: BoxFit.contain,
              excludeFromSemantics: true,
              errorBuilder: (_, _, _) => fallback(),
            ),
    );
  }

  @override
  Widget build(BuildContext context) {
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
                _icon(item, side),
                Expanded(
                  child: Column(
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
                      Row(
                        spacing: 6,
                        children: [
                          Expanded(
                            child: Text(
                              item.author,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: context.listSubtitleStyle,
                            ),
                          ),
                          _Downloads(item.downloads),
                        ],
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
                  child: _icon(selected, 72),
                ),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    spacing: 6,
                    children: [
                      _Title(selected.title),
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
                              child: Text(
                                tr('Retry loading description', '重新加载介绍'),
                              ),
                            )
                          else if (data == null)
                            const LinearProgressIndicator(),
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
      message: tr('Open author page', '打开作者主页'),
      child: PressSurface(
        shape: AppShape.sm,
        fill: const Color(0x00000000),
        onPressed: () => open(url),
        child: label,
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

  (FaIconData, String) _display(PackLink link) {
    final host = Uri.parse(link.url).host;
    final name = link.label;
    if (host == 'discord.gg' ||
        host == 'discord.com' ||
        host.endsWith('.discord.com')) {
      return (FontAwesomeIcons.discord, 'Discord');
    }
    if (host == 'patreon.com' || host.endsWith('.patreon.com')) {
      return (FontAwesomeIcons.patreon, 'Patreon');
    }
    if (host == 'paypal.me' ||
        host == 'paypal.com' ||
        host.endsWith('.paypal.com')) {
      return (FontAwesomeIcons.paypal, 'PayPal');
    }
    return switch (name.toLowerCase()) {
      'issues' => (FontAwesomeIcons.bug, tr('Issues', '问题反馈')),
      'wiki' => (FontAwesomeIcons.book, 'Wiki'),
      'source' || 'source code' => (
        host == 'github.com' ? FontAwesomeIcons.github : FontAwesomeIcons.code,
        tr('Source', '源代码'),
      ),
      'donate' ||
      'donation' ||
      'sponsor' => (FontAwesomeIcons.heart, tr('Sponsor', '赞助')),
      _ => (
        host == 'github.com' ? FontAwesomeIcons.github : FontAwesomeIcons.globe,
        name.isEmpty || name.contains('://') ? host : name,
      ),
    };
  }

  @override
  Widget build(BuildContext context) {
    final label = tr('Project links', '相关链接');
    return IconButton(
      tooltip: label,
      icon: const GlyphIcon(Glyphs.more, size: 18),
      onPressed: () async {
        final target = await Navigator.of(context).push(
          AnchoredPopupRoute<String>(
            barrierLabel: label,
            placement: PopupPlacement.overAnchorEnd,
            anchorOf: () {
              if (!context.mounted) return null;
              final box = context.findRenderObject()! as RenderBox;
              return box.localToGlobal(Offset.zero) & box.size;
            },
            builder: (menu) => Surface(
              shape: AppShape.lg,
              color: SurfaceLevel.card.colorOf(menu.colorScheme),
              clipBehavior: Clip.antiAlias,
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
                            final (icon, text) = _display(link);
                            return PressSurface(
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
                                minHeight: 42,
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
    );
  }
}

class _Title extends StatelessWidget {
  const _Title(this.value);
  final String value;
  @override
  Widget build(BuildContext context) {
    final style = AppTextStyle.headline
        .of(context, emphasized: true)
        .copyWith(fontSize: 20);
    return Tooltip(
      message: value,
      child: context.disableAnimations
          ? Text(
              value,
              style: style,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
            )
          : AutoScrollText(
              value.replaceAll('\n', ' '),
              style: style,
              mode: AutoScrollTextMode.bouncing,
              velocity: const Velocity(pixelsPerSecond: Offset(38, 0)),
              delayBefore: const Duration(milliseconds: 1200),
              pauseAtEnd: const Duration(milliseconds: 1200),
              pauseBetween: const Duration(seconds: 2),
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
      label: tr('Open modpack page', '打开整合包主页'),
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
                  child: AnimatedOpacity(
                    opacity: hover || focused ? 1 : 0,
                    duration: context.motionDuration(
                      const Duration(milliseconds: 140),
                    ),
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
