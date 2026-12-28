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
    Widget texture(String key, {Color? tint}) => Image.asset(
      'assets/icons/$key.png',
      width: size,
      height: size,
      fit: BoxFit.contain,
      excludeFromSemantics: true,
      color: tint,
      colorBlendMode: BlendMode.modulate,
      filterQuality: FilterQuality.none,
    );
    if (icon != 'grass') return texture(icon);
    Widget face(
      String name,
      double x,
      double y,
      double a,
      double b,
      double c,
      double d,
      Color tint,
    ) => Transform(
      transform: Matrix4.identity()
        ..setEntry(0, 0, a)
        ..setEntry(1, 0, b)
        ..setEntry(0, 1, c)
        ..setEntry(1, 1, d)
        ..setTranslationRaw(size * x, size * y, 0),
      child: texture(name, tint: tint),
    );
    return SizedBox.square(
      dimension: size,
      child: Stack(
        children: [
          face(
            'grass_block_side',
            0,
            .25,
            .5,
            .25,
            0,
            .5,
            const Color(0xffffffff),
          ),
          face(
            'grass_block_side',
            .5,
            .5,
            .5,
            -.25,
            0,
            .5,
            const Color(0xffc6c6c6),
          ),
          face(
            'grass_block_top',
            .5,
            0,
            .5,
            .25,
            -.5,
            .25,
            const Color(0xff98d663),
          ),
        ],
      ),
    );
  }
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
