import 'package:flutter/widgets.dart';
import 'package:prism_ui/icons/icons.dart';
import 'package:prism_ui/prism_ui.dart';

import 'pack_filter_menu.dart';
import 'selection.dart';
import 'src/rust/api.dart';
import 'strings.dart';
import 'tabler.dart';

// Order and keys follow each provider's sort menu in Prism Launcher.
enum PackSort {
  relevance(Tabler.arrowsSort),
  downloads(Tabler.download),
  follows(Tabler.heart),
  newest(Tabler.calendarPlus),
  updated(Tabler.clock),
  featured(Tabler.star),
  popularity(Tabler.trendingUp),
  nameOrder(Tabler.sortAscendingLetters),
  author(Tabler.user),
  category(Tabler.layoutGrid),
  gameVersion(Tabler.cube);

  const PackSort(this.glyph);
  final Glyph glyph;

  String get key => this == nameOrder ? 'name' : name;
  String get label => switch (this) {
    PackSort.relevance => t.modpacks.relevance,
    PackSort.downloads => t.modpacks.downloads,
    PackSort.follows => t.modpacks.followers,
    PackSort.newest => t.modpacks.newest,
    PackSort.updated => t.modpacks.lastUpdated,
    PackSort.featured => t.modpacks.featured,
    PackSort.popularity => t.modpacks.popularity,
    PackSort.nameOrder => t.modpacks.name,
    PackSort.author => t.modpacks.author,
    PackSort.category => t.modpacks.category,
    PackSort.gameVersion => t.modpacks.gameVersion,
  };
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
    final filters = t.modpacks.filters;
    final ordering = t.modpacks.sortBy(field: sort.label.toLowerCase());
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
          child: ChoiceSurface(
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
              ? const GlyphIcon(Tabler.filter, size: 20)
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
