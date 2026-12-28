import 'package:flutter/widgets.dart';
import 'package:prism_ui/icons/icons.dart';
import 'package:prism_ui/prism_ui.dart';

import 'pack_filter_menu.dart';
import 'pack_results.dart';
import 'src/rust/api.dart';
import 'strings.dart';

const _filter = Glyph([
  GlyphPath('M3 5 H21 M6 12 H18 M10 19 H14', role: GlyphRole.line),
]);
const _star = Glyph([
  GlyphPath(
    'M12 2 L15 8 L22 9 L17 14 L18 21 L12 18 L6 21 L7 14 L2 9 L9 8 Z',
    role: GlyphRole.line,
  ),
]);
const _calendar = Glyph([
  GlyphBox(3, 5, 21, 21, 3, role: GlyphRole.line),
  GlyphPath(
    'M3 10 H21 M8 3 V7 M16 3 V7 M12 13 V18 M9.5 15.5 H14.5',
    role: GlyphRole.line,
  ),
]);
const _clock = Glyph([
  GlyphCircle(12, 12, 9, role: GlyphRole.line),
  GlyphPath('M12 6 V12 L16 15', role: GlyphRole.line),
]);

// Order and keys follow each provider's sort menu in Prism Launcher.
enum PackSort {
  relevance(Glyphs.search, 'Relevance', '相关度'),
  downloads(downloadGlyph, 'Downloads', '下载量'),
  follows(
    Glyph([
      GlyphPath(
        'M12 21 L4 13 C-3 6 6 0 12 7 C18 0 27 6 20 13 Z',
        role: GlyphRole.line,
      ),
    ]),
    'Followers',
    '关注人数',
  ),
  newest(_calendar, 'Newest', '发布时间'),
  updated(_clock, 'Last updated', '最近更新'),
  featured(_star, 'Featured', '精选'),
  popularity(
    Glyph([
      GlyphPath(
        'M3 18 L10 11 L14 15 L21 6 M14 6 H21 V13',
        role: GlyphRole.line,
      ),
    ]),
    'Popularity',
    '热门程度',
  ),
  nameOrder(
    Glyph([
      GlyphPath(
        'M3 18 L8 5 L13 18 M5 14 H11 M18 5 V19 M15 16 L18 19 L21 16',
        role: GlyphRole.line,
      ),
    ]),
    'Name',
    '名称',
  ),
  author(
    Glyph([
      GlyphCircle(12, 7, 4, role: GlyphRole.line),
      GlyphPath(
        'M4 21 V19 Q4 14 12 14 Q20 14 20 19 V21 Z',
        role: GlyphRole.line,
      ),
    ]),
    'Author',
    '作者',
  ),
  category(
    Glyph([
      GlyphBox(3, 3, 10, 10, 2, role: GlyphRole.line),
      GlyphBox(14, 3, 21, 10, 2, role: GlyphRole.line),
      GlyphBox(3, 14, 10, 21, 2, role: GlyphRole.line),
      GlyphBox(14, 14, 21, 21, 2, role: GlyphRole.line),
    ]),
    'Category',
    '分类',
  ),
  gameVersion(
    Glyph([
      GlyphPath(
        'M3 7 L12 2 L21 7 V17 L12 22 L3 17 Z M3 7 L12 12 L21 7 M12 12 V22',
        role: GlyphRole.line,
      ),
    ]),
    'Game version',
    '游戏版本',
  );

  const PackSort(this.glyph, this.en, this.zh);
  final Glyph glyph;
  final String en, zh;
  String get key => this == nameOrder ? 'name' : name;
  String get label => tr(en, zh);
  static const modrinth = [relevance, downloads, follows, newest, updated];
  static const curseforge = [
    featured,
    popularity,
    updated,
    nameOrder,
    author,
    downloads,
    category,
    gameVersion,
  ];
}

class PackControls extends StatelessWidget {
  const PackControls({
    super.key,
    required this.curseforge,
    required this.sort,
    required this.tags,
    required this.onSort,
    required this.onTags,
    required this.categories,
    required this.search,
  });
  final bool curseforge;
  final PackSort sort;
  final PackFilterSelection tags;
  final ValueChanged<PackSort> onSort;
  final ValueChanged<PackFilterSelection> onTags;
  final Future<PackFilterOptions> Function() categories;
  final Widget search;

  Future<void> _menu(BuildContext anchor, String label, WidgetBuilder builder) {
    return Navigator.of(anchor).push(
      AnchoredPopupRoute<void>(
        builder: builder,
        barrierLabel: label,
        anchorOf: () {
          if (!anchor.mounted) return null;
          final box = anchor.findRenderObject()! as RenderBox;
          return box.localToGlobal(Offset.zero) & box.size;
        },
        placement: PopupPlacement.overAnchorStart,
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final filters = tr('Filters', '筛选');
    final ordering = tr(
      'Sort by ${sort.label.toLowerCase()}',
      '按${sort.label}排序',
    );
    Widget button(
      String label,
      Widget icon,
      void Function(BuildContext) open,
    ) => Builder(
      builder: (anchor) => Tooltip(
        message: label,
        child: Semantics(
          label: label,
          button: true,
          child: PressSurface(
            fill: context.colorScheme.surfaceContainerHigh,
            shape: AppShape.circle,
            onPressed: () => open(anchor),
            child: SizedBox.square(dimension: 40, child: Center(child: icon)),
          ),
        ),
      ),
    );
    return Row(
      spacing: 8,
      children: [
        button(
          tags.count == 0 ? filters : '$filters (${tags.count})',
          tags.count == 0
              ? const GlyphIcon(_filter, size: 20)
              : Text('${tags.count}', style: context.listTitleStyle),
          (anchor) async {
            final picked = tags.copy();
            await _menu(
              anchor,
              filters,
              (_) => PackFilterMenu(
                load: categories,
                selection: picked,
                curseforge: curseforge,
              ),
            );
            if (anchor.mounted) onTags(picked);
          },
        ),
        button(
          ordering,
          GlyphIcon(sort.glyph, size: 19),
          (anchor) => _menu(
            anchor,
            ordering,
            (_) => PopupMenu(
              items: [
                for (final option
                    in curseforge ? PackSort.curseforge : PackSort.modrinth)
                  PopupMenuItem(
                    label: option.label,
                    glyph: option.glyph,
                    checked: sort == option,
                    onPressed: () {
                      if (anchor.mounted && sort != option) onSort(option);
                    },
                  ),
              ],
            ),
          ),
        ),
        Expanded(child: search),
      ],
    );
  }
}
