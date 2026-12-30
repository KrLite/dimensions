import 'dart:io';
import 'dart:ui' as ui;

import 'package:file_selector/file_selector.dart';
import 'package:font_awesome_flutter/font_awesome_flutter.dart';
import 'package:flutter/services.dart';
import 'package:flutter/rendering.dart' show OverflowBoxFit;
import 'package:flutter/widgets.dart';
import 'package:prism_ui/icons/icons.dart';
import 'package:prism_ui/prism_ui.dart';

import 'filtered_list.dart';
import 'group_combo.dart';
import 'motion.dart';
import 'selection.dart';
import 'src/rust/api.dart';
import 'strings.dart';
import 'step_indicator.dart';

part 'instance_icons.dart';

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
        child: Text(t.instances.previous),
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
    this.tall = false,
  });
  final int step;
  final List<String> labels;
  final ValueChanged<int> onBack;
  final Widget child;
  final bool busy, wide, tall;

  @override
  State<CreationSheet> createState() => _CreationSheetState();
}

class CreationViewport extends StatelessWidget {
  const CreationViewport({super.key, required this.child});
  final Widget child;
  @override
  Widget build(BuildContext context) => ClipRect(
    clipper: const _PageClip(),
    child: SingleChildScrollView(
      primary: false,
      clipBehavior: Clip.none,
      child: child,
    ),
  );
}

// Pressed connected buttons expand into the sheet gutter, not into layout.
class _PageClip extends CustomClipper<Rect> {
  const _PageClip();
  @override
  Rect getClip(Size size) => Rect.fromLTRB(-8, 0, size.width + 8, size.height);
  @override
  bool shouldReclip(_PageClip oldClipper) => false;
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
              constraints: BoxConstraints(maxHeight: widget.tall ? 760 : 620),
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
                            clipper: const _PageClip(),
                            child: MotionSize(
                              duration: duration,
                              curve: Curves.easeInOutCubic,
                              child: AnimatedSwitcher(
                                duration: duration,
                                switchInCurve: Curves.easeInOutCubic,
                                switchOutCurve: Curves.easeInOutCubic,
                                // Only the destination participates in layout.
                                // The outgoing page is an overlay, so AnimatedSize
                                // follows the same motion clock as the slide
                                // instead of starting after the slide finishes.
                                layoutBuilder: (current, previous) => Stack(
                                  alignment: Alignment.topCenter,
                                  clipBehavior: Clip.none,
                                  children: [
                                    ?current,
                                    for (final page in previous)
                                      Positioned(
                                        key: page.key,
                                        top: 0,
                                        child: ExcludeFocus(
                                          child: IgnorePointer(
                                            child: ExcludeSemantics(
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
                              tooltip: t.common.close,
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
  String? preset = 'grass';
  Uint8List? upload;

  Future<String> resolveIcon(bool preview) async =>
      preset ?? await storeInstanceIcon(preview: preview, png: upload!);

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
    this.iconHeight = 182,
  });
  final double iconHeight;
  final VoidCallback? onSubmit;
  final InstanceDraft draft;
  final bool preview;
  @override
  State<InstanceIdentity> createState() => _InstanceIdentityState();
}

class _InstanceIdentityState extends State<InstanceIdentity> {
  late final groups = instanceGroups(preview: widget.preview);
  @override
  Widget build(BuildContext context) {
    final draft = widget.draft;
    final colors = context.colorScheme;
    return FilledInputTheme(
      fillColor: colors.surfaceContainerHighest,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: 12,
        children: [
          Row(
            spacing: 12,
            children: [
              SizedBox.square(
                dimension: 44,
                child: draft.preset == null
                    ? Image.memory(draft.upload!, fit: BoxFit.contain)
                    : InstanceIcon(draft.preset!, size: 44),
              ),
              Expanded(
                child: TextField(
                  controller: draft.name,
                  autofocus: true,
                  textInputAction: TextInputAction.next,
                  decoration: InputDecoration(hintText: t.common.instanceName),
                ),
              ),
            ],
          ),
          FutureBuilder<List<String>>(
            future: groups,
            builder: (context, snapshot) => GroupCombo(
              controller: draft.group,
              groups: snapshot.data ?? const [],
              onSubmit: widget.onSubmit,
              hint: t.instances.optionalGroup,
            ),
          ),
          _IconPicker(
            draft: draft,
            height: widget.iconHeight,
            onChanged: () => setState(() {}),
          ),
        ],
      ),
    );
  }
}
