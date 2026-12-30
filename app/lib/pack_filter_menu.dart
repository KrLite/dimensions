import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:prism_ui/icons/icons.dart';
import 'package:prism_ui/prism_ui.dart';

import 'game_tags.dart';
import 'menu_surface.dart';
import 'motion.dart';
import 'selection.dart';
import 'src/rust/api.dart';
import 'strings.dart';
import 'tabler.dart';

class PackFilterSelection {
  final Set<String> categories = {};
  final Set<String> loaders = {};
  final Set<String> versions = {};
  final Set<String> releaseTypes = {};
  bool openSource = false;
  bool majorOnly = true;

  int get count =>
      categories.length +
      loaders.length +
      versions.length +
      releaseTypes.length +
      (openSource ? 1 : 0);

  PackFilterSelection copy() => PackFilterSelection()
    ..categories.addAll(categories)
    ..loaders.addAll(loaders)
    ..versions.addAll(versions)
    ..releaseTypes.addAll(releaseTypes)
    ..openSource = openSource
    ..majorOnly = majorOnly;

  bool sameQuery(PackFilterSelection other) =>
      openSource == other.openSource &&
      setEquals(categories, other.categories) &&
      setEquals(loaders, other.loaders) &&
      setEquals(versions, other.versions);
}

class PackFilterMenu extends StatefulWidget {
  const PackFilterMenu({
    super.key,
    required this.load,
    required this.selection,
    required this.curseforge,
  });
  final bool curseforge;

  final Future<PackFilterOptions> Function() load;
  final PackFilterSelection selection;

  @override
  State<PackFilterMenu> createState() => _PackFilterMenuState();
}

typedef _Group = ({String title, List<PackTag> tags, Set<String> selected});

class _PackFilterMenuState extends State<PackFilterMenu> {
  static const _divider = Divider(height: 17, thickness: 1);
  static const _duration = Duration(milliseconds: 160);
  late Future<PackFilterOptions> _options = Future.sync(widget.load);
  _Group? _group;
  Set<String>? _majorIds;

  void _back() => setState(() => _group = null);

  @override
  Widget build(BuildContext context) {
    return MenuSurface(
      child: Container(
        width: 272,
        constraints: const BoxConstraints(maxHeight: 416),
        padding: const EdgeInsets.all(8),
        child: FutureBuilder(
          future: _options,
          builder: (context, snapshot) {
            if (snapshot.connectionState != ConnectionState.done) {
              return SizedBox(
                height: 64,
                child: Center(
                  child: AppActivity(semanticLabel: t.modpacks.loadingFilters),
                ),
              );
            }
            final options = snapshot.data;
            if (options == null) return _retry();
            final group = _group;
            final page = group == null
                ? _root(options)
                : _choices(group, options);
            final reduced = Motion.fadesOnly(context);
            final duration = reduced
                ? const Duration(milliseconds: 100)
                : context.motionDuration(_duration);
            return CallbackShortcuts(
              bindings: {
                if (group != null) ...{
                  const SingleActivator(LogicalKeyboardKey.arrowLeft): _back,
                  const SingleActivator(LogicalKeyboardKey.escape): _back,
                },
              },
              child: FocusScope(
                autofocus: true,
                child: duration == Duration.zero
                    ? page
                    : LayoutBuilder(
                        builder: (context, constraints) {
                          final pages = AnimatedSwitcher(
                            duration: duration,
                            switchInCurve: reduced
                                ? Curves.linear
                                : Curves.easeOutCubic,
                            switchOutCurve: reduced
                                ? Curves.linear
                                : Curves.easeInCubic,
                            transitionBuilder: reduced
                                ? AnimatedSwitcher.defaultTransitionBuilder
                                : _slide,
                            layoutBuilder: (current, previous) => Stack(
                              alignment: Alignment.topCenter,
                              clipBehavior: Clip.none,
                              children: [
                                for (final child in previous)
                                  Positioned(
                                    key: child.key,
                                    top: 0,
                                    left: 0,
                                    right: 0,
                                    child: ConstrainedBox(
                                      constraints: BoxConstraints(
                                        maxHeight: constraints.maxHeight,
                                      ),
                                      child: ExcludeFocus(
                                        child: ExcludeSemantics(
                                          child: IgnorePointer(child: child),
                                        ),
                                      ),
                                    ),
                                  ),
                                ?current,
                              ],
                            ),
                            child: KeyedSubtree(
                              key: ValueKey(group == null),
                              child: page,
                            ),
                          );
                          return reduced
                              ? ClipRect(child: pages)
                              : MotionSize(duration: duration, child: pages);
                        },
                      ),
              ),
            );
          },
        ),
      ),
    );
  }

  static Widget _slide(Widget child, Animation<double> animation) {
    final root = child.key == const ValueKey(true);
    return SlideTransition(
      position: Tween(
        begin: Offset(root ? -1 : 1, 0),
        end: Offset.zero,
      ).animate(animation),
      child: child,
    );
  }

  Widget _retry() => _row(
    t.modpacks.retryLoadingFilters,
    () => setState(() {
      _options = Future.sync(widget.load);
    }),
  );

  Widget _root(PackFilterOptions options) {
    final draft = widget.selection;
    final rows = <Widget>[];
    void group(String title, List<PackTag> tags, Set<String> selected) {
      if (tags.isEmpty) return;
      void open() => setState(
        () => _group = (title: title, tags: tags, selected: selected),
      );
      rows.add(
        _row(
          title,
          open,
          submenu: true,
          trailing: [
            if (selected.isNotEmpty)
              Text('${selected.length}', style: context.listSubtitleStyle),
            const GlyphIcon(Tabler.chevronRight, size: 16),
          ],
        ),
      );
    }

    group(t.modpacks.categories, options.categories, draft.categories);
    if (rows.isNotEmpty &&
        (options.loaders.isNotEmpty || options.versions.isNotEmpty)) {
      rows.add(_divider);
    }
    group(t.modpacks.modLoaders, options.loaders, draft.loaders);
    group(t.modpacks.gameVersions, options.versions, draft.versions);
    if (rows.isNotEmpty &&
        (options.releaseTypes.isNotEmpty || options.openSource)) {
      rows.add(_divider);
    }
    group(t.modpacks.releaseTypes, options.releaseTypes, draft.releaseTypes);
    if (options.openSource) {
      rows.add(
        _toggle(
          t.modpacks.openSourceOnly,
          draft.openSource,
          (value) => draft.openSource = value,
        ),
      );
    }
    if (draft.count > 0) {
      if (rows.isNotEmpty) rows.add(_divider);
      rows.add(
        _row(
          t.modpacks.clearAllFilters,
          () => setState(() {
            draft.categories.clear();
            draft.loaders.clear();
            draft.versions.clear();
            draft.releaseTypes.clear();
            draft.openSource = false;
          }),
          leading: const GlyphIcon(Tabler.circleX, size: 16),
        ),
      );
    }
    if (rows.isEmpty) return _retry();
    return SingleChildScrollView(
      primary: false,
      child: Column(mainAxisSize: MainAxisSize.min, children: rows),
    );
  }

  Widget _choices(_Group group, PackFilterOptions options) {
    final draft = widget.selection;
    final releaseTypes = identical(group.selected, draft.releaseTypes);
    final versions =
        identical(group.selected, draft.versions) &&
        options.majorVersions.isNotEmpty;
    var tags = group.tags;
    final limit = widget.curseforge
        ? (identical(group.selected, draft.versions)
              ? 4
              : identical(group.selected, draft.loaders)
              ? 5
              : 10)
        : null;
    if (versions && draft.majorOnly) {
      final major = _majorIds ??= options.majorVersions.toSet();
      // Keep selected minor versions reachable until explicitly unchecked.
      tags = [
        for (final tag in tags)
          if (major.contains(tag.id) || group.selected.contains(tag.id)) tag,
      ];
    }
    return Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        Semantics(
          hint: t.modpacks.backToFilters,
          child: _row(
            group.title,
            _back,
            leading: const GlyphIcon(Tabler.chevronLeft, size: 16),
          ),
        ),
        if (versions)
          _toggle(
            t.modpacks.majorVersionsOnly,
            draft.majorOnly,
            (value) => draft.majorOnly = value,
          ),
        if (releaseTypes)
          Text(t.modpacks.versionListHint, style: context.listSubtitleStyle),
        if (widget.curseforge &&
            identical(group.selected, draft.loaders) &&
            draft.versions.isEmpty)
          Text(
            t.modpacks.chooseGameVersionFirst,
            style: context.listSubtitleStyle,
          ),
        _divider,
        Flexible(
          child: ListView.builder(
            primary: false,
            padding: EdgeInsets.zero,
            shrinkWrap: true,
            itemCount: tags.length,
            itemBuilder: (context, index) {
              final tag = tags[index];
              final checked = group.selected.contains(tag.id);
              return Semantics(
                key: ValueKey(tag.id),
                checked: checked,
                child: _row(
                  releaseTypes ? channelLabel(tag.id) : tag.name,
                  !checked &&
                          ((limit != null && group.selected.length >= limit) ||
                              (widget.curseforge &&
                                  identical(group.selected, draft.loaders) &&
                                  draft.versions.isEmpty))
                      ? null
                      : () => setState(() {
                          if (!group.selected.remove(tag.id)) {
                            group.selected.add(tag.id);
                          }
                          if (widget.curseforge && draft.versions.isEmpty) {
                            draft.loaders.clear();
                          }
                        }),
                  trailing: [
                    if (checked) const GlyphIcon(Tabler.check, size: 20),
                  ],
                ),
              );
            },
          ),
        ),
      ],
    );
  }

  Widget _toggle(String label, bool value, ValueChanged<bool> change) {
    void update(bool next) => setState(() => change(next));
    return Semantics(
      toggled: value,
      child: _row(
        label,
        () => update(!value),
        trailing: [
          ExcludeFocus(
            child: ExcludeSemantics(
              child: Switch(value: value, onChanged: update),
            ),
          ),
        ],
      ),
    );
  }

  Widget _row(
    String label,
    VoidCallback? press, {
    bool submenu = false,
    Widget? leading,
    List<Widget> trailing = const [],
  }) => ChoiceSurface(
    fill: const Color(0x00000000),
    shape: AppShape.md,
    padding: const EdgeInsets.symmetric(horizontal: 12),
    minimum: const BoxConstraints(minHeight: 44),
    onPressed: press,
    onKeyEvent: !submenu
        ? null
        : (node, event) {
            if (event is! KeyDownEvent ||
                event.logicalKey != LogicalKeyboardKey.arrowRight) {
              return KeyEventResult.ignored;
            }
            press?.call();
            return KeyEventResult.handled;
          },
    child: Row(
      spacing: 8,
      children: [
        ?leading,
        Expanded(
          child: Text(label, maxLines: 2, overflow: TextOverflow.ellipsis),
        ),
        ...trailing,
      ],
    ),
  );
}
