import 'package:flutter/services.dart';
import 'package:flutter/rendering.dart' show OverflowBoxFit;
import 'package:flutter/widgets.dart';
import 'package:prism_ui/icons/icons.dart';
import 'package:prism_ui/prism_ui.dart';

import 'motion.dart';
import 'selection.dart';
import 'src/rust/api.dart';
import 'strings.dart';
import 'step_indicator.dart';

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

class CreationActions extends StatelessWidget {
  const CreationActions({
    super.key,
    required this.back,
    this.next,
    this.search,
  });
  final VoidCallback? back;
  final Widget? next, search;

  @override
  Widget build(BuildContext context) => Row(
    mainAxisAlignment: MainAxisAlignment.end,
    spacing: 8,
    children: [
      if (search case final field?) Expanded(child: field),
      TextButton(
        key: ValueKey(('back', back != null)),
        onPressed: back,
        child: Text(tr('Previous', '上一步')),
      ),
      ?next,
    ],
  );
}

class CreationSheet extends StatefulWidget {
  const CreationSheet({
    super.key,
    required this.step,
    required this.labels,
    required this.onBack,
    required this.child,
    this.busy = false,
    this.wide = false,
  });
  final int step;
  final List<String> labels;
  final ValueChanged<int> onBack;
  final Widget child;
  final bool busy, wide;

  @override
  State<CreationSheet> createState() => _CreationSheetState();
}

class _CreationSheetState extends State<CreationSheet> {
  double direction = 1;
  late bool previousWide = widget.wide;

  @override
  void didUpdateWidget(CreationSheet oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.step != widget.step) {
      direction = widget.step > oldWidget.step ? 1 : -1;
      previousWide = oldWidget.wide;
    }
  }

  @override
  Widget build(BuildContext context) {
    final fade = Motion.fadesOnly(context);
    final duration = fade
        ? const Duration(milliseconds: 100)
        : context.motionDuration(const Duration(milliseconds: 280));
    final back = widget.step == 0 || widget.busy
        ? null
        : () => widget.onBack(widget.step - 1);
    return PopScope<Instance>(
      canPop: !widget.busy,
      child: CreationKeys(
        back: back,
        child: Center(
          widthFactor: 1,
          heightFactor: 1,
          child: Padding(
            padding: const EdgeInsets.all(20),
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxHeight: 560),
              child: Surface(
                color: context.colorScheme.surfaceContainerLow,
                shape: AppShape.all(AppCorner.alert),
                clipBehavior: Clip.antiAlias,
                child: Stack(
                  children: [
                    Padding(
                      padding: const EdgeInsets.fromLTRB(20, 72, 20, 20),
                      child: LayoutBuilder(
                        builder: (context, constraints) {
                          double width(bool wide) =>
                              constraints.constrainWidth(wide ? 840 : 500);
                          // Both pages share the same moving edge, even when
                          // the previous page is wider than its destination.
                          final distance =
                              (width(previousWide) + width(widget.wide)) / 2;
                          return ClipRect(
                            child: MotionSize(
                              duration: duration,
                              curve: Curves.easeInOutCubic,
                              child: AnimatedSwitcher(
                                duration: duration,
                                switchInCurve: Curves.easeInOutCubic,
                                switchOutCurve: Curves.easeInOutCubic,
                                layoutBuilder: (current, previous) => Stack(
                                  clipBehavior: Clip.none,
                                  children: [
                                    for (final page in [...previous, ?current])
                                      Positioned(
                                        key: page.key,
                                        left: page == current ? null : 0,
                                        right: page == current ? null : 0,
                                        top: page == current ? null : 0,
                                        bottom: page == current ? null : 0,
                                        child: ExcludeFocus(
                                          excluding: page != current,
                                          child: IgnorePointer(
                                            ignoring: page != current,
                                            child: ExcludeSemantics(
                                              excluding: page != current,
                                              child: OverflowBox(
                                                fit:
                                                    OverflowBoxFit.deferToChild,
                                                alignment: Alignment.topCenter,
                                                minWidth: 0,
                                                maxWidth: constraints.maxWidth,
                                                minHeight: 0,
                                                maxHeight:
                                                    constraints.maxHeight,
                                                child: page,
                                              ),
                                            ),
                                          ),
                                        ),
                                      ),
                                  ],
                                ),
                                transitionBuilder: (child, animation) => fade
                                    ? FadeTransition(
                                        opacity: animation,
                                        child: child,
                                      )
                                    : AnimatedBuilder(
                                        animation: animation,
                                        child: child,
                                        builder: (context, content) {
                                          final sign =
                                              animation.status ==
                                                  AnimationStatus.reverse
                                              ? -direction
                                              : direction;
                                          return Transform.translate(
                                            offset: Offset(
                                              (1 - animation.value) *
                                                  sign *
                                                  distance,
                                              0,
                                            ),
                                            child: content,
                                          );
                                        },
                                      ),
                                child: SizedBox(
                                  key: ValueKey(widget.step),
                                  width: width(widget.wide),
                                  child: widget.child,
                                ),
                              ),
                            ),
                          );
                        },
                      ),
                    ),
                    Positioned(
                      top: 16,
                      left: 14,
                      right: 14,
                      height: 40,
                      child: Row(
                        spacing: 8,
                        children: [
                          Expanded(
                            child: StepIndicator(
                              labels: widget.labels,
                              current: widget.step,
                              onBack: widget.busy ? null : widget.onBack,
                            ),
                          ),
                          SizedBox(
                            width: 40,
                            child: IconButton(
                              key: ValueKey(widget.busy),
                              icon: const GlyphIcon(Glyphs.close, size: 18),
                              tooltip: tr('Close', '关闭'),
                              onPressed: widget.busy
                                  ? null
                                  : () => Navigator.maybePop(context),
                            ),
                          ),
                        ],
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

// A stronger state layer than Prism's default 4% desktop hover, confined to
// selectable sheet content so the surrounding surface never lights up.
class ChoiceSurface extends StatefulWidget {
  const ChoiceSurface({
    super.key,
    required this.shape,
    required this.fill,
    required this.onPressed,
    required this.child,
    this.selected = false,
    this.padding = EdgeInsets.zero,
  });
  final OutlinedBorder shape;
  final Color fill;
  final VoidCallback? onPressed;
  final Widget child;
  final bool selected;
  final EdgeInsets padding;
  @override
  State<ChoiceSurface> createState() => _ChoiceSurfaceState();
}

class _ChoiceSurfaceState extends State<ChoiceSurface> {
  bool hovered = false;
  @override
  Widget build(BuildContext context) => MouseRegion(
    onEnter: (_) => setState(() => hovered = true),
    onExit: (_) => setState(() => hovered = false),
    child: PressSurface(
      shape: widget.shape,
      showsHover: false,
      selected: widget.selected,
      fill: hovered && widget.onPressed != null
          ? Color.alphaBlend(
              context.colorScheme.onSurface.withValues(alpha: .10),
              widget.fill,
            )
          : widget.fill,
      padding: widget.padding,
      onPressed: widget.onPressed,
      child: widget.child,
    ),
  );
}

class SelectionSurface extends StatelessWidget {
  const SelectionSurface({
    super.key,
    required this.selected,
    required this.height,
    required this.onPressed,
    required this.child,
    required this.padding,
    this.corner = AppCorner.sm,
  });
  final bool selected;
  final double height, corner;
  final VoidCallback? onPressed;
  final EdgeInsets padding;
  final Widget child;

  @override
  Widget build(BuildContext context) => TweenAnimationBuilder<double>(
    tween: Tween(end: selected ? height / 2 : corner),
    curve: Curves.easeOutCubic,
    duration: context.motionDuration(const Duration(milliseconds: 200)),
    builder: (_, radius, content) => ChoiceSurface(
      shape: AppShape.all(radius),
      fill: context.colorScheme.choiceFill(selected),
      selected: selected,
      padding: padding,
      onPressed: onPressed,
      child: content!,
    ),
    child: child,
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
                        child: ChoiceSurface(
                          selected: draft.icon == icon.key,
                          shape: AppShape.all(12),
                          fill: colors.choiceFill(draft.icon == icon.key),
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
