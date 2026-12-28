import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:prism_ui/icons/icons.dart';
import 'package:prism_ui/prism_ui.dart';

import 'src/rust/api.dart';
import 'strings.dart';

class CreationKeys extends StatelessWidget {
  const CreationKeys({super.key, required this.child, this.back});
  final Widget child;
  final VoidCallback? back;

  @override
  Widget build(BuildContext context) => CallbackShortcuts(
    bindings: {
      const SingleActivator(
        LogicalKeyboardKey.escape,
        includeRepeats: false,
      ): () =>
          Navigator.maybePop(context),
      if (back case final previous?) ...{
        const SingleActivator(
          LogicalKeyboardKey.bracketLeft,
          meta: true,
          includeRepeats: false,
        ): previous,
        const SingleActivator(
          LogicalKeyboardKey.arrowLeft,
          alt: true,
          includeRepeats: false,
        ): previous,
      },
    },
    child: FocusScope(autofocus: true, child: child),
  );
}

class InstanceIcon extends StatelessWidget {
  const InstanceIcon(this.icon, {super.key, this.size = 34});
  final String icon;
  final double size;
  @override
  Widget build(BuildContext context) {
    return Image.asset(
      'assets/icons/$icon.png',
      width: size,
      height: size,
      fit: BoxFit.contain,
      excludeFromSemantics: true,
      filterQuality: icon == 'grass'
          ? FilterQuality.medium
          : FilterQuality.none,
    );
  }
}

class CreationTransition extends StatefulWidget {
  const CreationTransition({
    super.key,
    required this.step,
    required this.child,
  });
  final int step;
  final Widget child;
  @override
  State<CreationTransition> createState() => _CreationTransitionState();
}

class _CreationTransitionState extends State<CreationTransition> {
  double direction = 1;
  @override
  void didUpdateWidget(CreationTransition oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.step != widget.step) {
      direction = widget.step > oldWidget.step ? 1 : -1;
    }
  }

  @override
  Widget build(BuildContext context) {
    final duration = context.motionDuration(const Duration(milliseconds: 240));
    return Center(
      widthFactor: 1,
      heightFactor: 1,
      child: ClipRect(
        child: AnimatedSize(
          duration: duration,
          curve: Curves.easeOutCubic,
          child: AnimatedSwitcher(
            duration: duration,
            switchInCurve: Curves.easeOutCubic,
            switchOutCurve: Curves.easeInCubic,
            layoutBuilder: (current, previous) => Stack(
              alignment: Alignment.center,
              children: [
                for (final old in previous)
                  Positioned.fill(
                    child: ExcludeFocus(
                      child: IgnorePointer(
                        child: ExcludeSemantics(
                          child: OverflowBox(maxHeight: 560, child: old),
                        ),
                      ),
                    ),
                  ),
                ?current,
              ],
            ),
            transitionBuilder: (child, animation) => AnimatedBuilder(
              animation: animation,
              child: child,
              builder: (context, content) {
                final offset =
                    (1 - animation.value) *
                    direction *
                    (animation.status == AnimationStatus.reverse ? -1 : 1);
                return FractionalTranslation(
                  translation: Offset(offset, 0),
                  child: content,
                );
              },
            ),
            child: KeyedSubtree(
              key: ValueKey(widget.step),
              child: widget.child,
            ),
          ),
        ),
      ),
    );
  }
}

class CreationProgress extends StatelessWidget {
  const CreationProgress(this.current, this.total, {super.key});
  final int current, total;
  @override
  Widget build(BuildContext context) => Semantics(
    liveRegion: true,
    label: tr('Step $current of $total', '第 $current 步，共 $total 步'),
    excludeSemantics: true,
    child: Text('$current / $total', style: context.listSubtitleStyle),
  );
}

class InstanceDraft {
  final name = TextEditingController();
  final group = TextEditingController();
  String icon = 'grass';
  void dispose() {
    name.dispose();
    group.dispose();
  }
}

class InstanceIdentity extends StatefulWidget {
  const InstanceIdentity({
    super.key,
    required this.draft,
    required this.preview,
    this.onSubmit,
  });
  final VoidCallback? onSubmit;
  final InstanceDraft draft;
  final bool preview;
  @override
  State<InstanceIdentity> createState() => _InstanceIdentityState();
}

class _InstanceIdentityState extends State<InstanceIdentity> {
  late final layouts = instanceLayouts(preview: widget.preview);
  @override
  Widget build(BuildContext context) {
    final draft = widget.draft;
    final colors = context.colorScheme;
    final icons = {
      'grass': tr('Grass block', '草方块'),
      'stone': tr('Stone', '石头'),
      'dirt': tr('Dirt', '泥土'),
      'diamond': tr('Diamond', '钻石'),
      'emerald': tr('Emerald', '绿宝石'),
      'gold': tr('Gold', '金锭'),
      'redstone': tr('Redstone', '红石'),
      'book': tr('Book', '书'),
      'apple': tr('Apple', '苹果'),
      'compass': tr('Compass', '指南针'),
      'ender_pearl': tr('Ender pearl', '末影珍珠'),
      'star': tr('Nether star', '下界之星'),
    };
    return FilledInputTheme(
      fillColor: colors.surfaceContainerHighest,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: 12,
        children: [
          TextField(
            controller: draft.name,
            autofocus: true,
            textInputAction: TextInputAction.next,
            decoration: InputDecoration(hintText: tr('Instance name', '实例名称')),
          ),
          Row(
            spacing: 6,
            children: [
              Expanded(
                child: TextField(
                  controller: draft.group,
                  onSubmitted: (_) => widget.onSubmit?.call(),
                  decoration: InputDecoration(
                    hintText: tr('Group (optional)', '分组（可选）'),
                  ),
                ),
              ),
              FutureBuilder<List<InstanceLayout>>(
                future: layouts,
                builder: (context, snapshot) {
                  final groups =
                      snapshot.data
                          ?.map((r) => r.group)
                          .where((g) => g.isNotEmpty)
                          .toSet()
                          .toList() ??
                      [];
                  if (groups.isEmpty) return const SizedBox.shrink();
                  groups.sort();
                  return PopupAnchor(
                    targetBuilder: (open) => IconButton(
                      icon: const GlyphIcon(Glyphs.chevronDown),
                      onPressed: open,
                      tooltip: tr('Choose group', '选择分组'),
                    ),
                    popupBuilder: (_) => PopupMenu(
                      items: [
                        for (final group in groups)
                          PopupMenuItem(
                            label: group,
                            checked: draft.group.text == group,
                            onPressed: () {
                              if (mounted) draft.group.text = group;
                            },
                          ),
                      ],
                    ),
                  );
                },
              ),
            ],
          ),
          LayoutBuilder(
            builder: (context, box) {
              final width = (box.maxWidth - 30) / 6;
              return Wrap(
                spacing: 6,
                runSpacing: 6,
                children: [
                  for (final icon in icons.entries)
                    Tooltip(
                      message: icon.value,
                      child: Semantics(
                        label: icon.value,
                        child: PressSurface(
                          selected: draft.icon == icon.key,
                          shape: AppShape.all(12),
                          fill: draft.icon == icon.key
                              ? colors.primaryContainer
                              : colors.surfaceContainerLow,
                          onPressed: () =>
                              setState(() => draft.icon = icon.key),
                          child: SizedBox(
                            width: width,
                            height: width.clamp(42.0, 64.0),
                            child: Center(
                              child: InstanceIcon(
                                icon.key,
                                size: width.clamp(18.0, 32.0),
                              ),
                            ),
                          ),
                        ),
                      ),
                    ),
                ],
              );
            },
          ),
        ],
      ),
    );
  }
}
