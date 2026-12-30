import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:prism_ui/icons/icons.dart';
import 'package:prism_ui/prism_ui.dart';

import 'app_theme.dart';
import 'edge_fade.dart';
import 'motion.dart';
import 'selection.dart';
import 'strings.dart';
import 'tabler.dart';

class TransferCard extends StatefulWidget {
  const TransferCard({
    super.key,
    required this.icon,
    required this.title,
    required this.status,
    required this.onDetails,
    this.onPause,
    this.onCancel,
    this.count,
    this.failed = false,
    this.body,
    this.actions = const [],
  });

  static const iconSize = 42.0;
  final Widget icon;
  final String title, status;
  final String? count;
  final VoidCallback onDetails;
  final VoidCallback? onPause, onCancel;
  final bool failed;
  final Widget? body;
  final List<Widget> actions;

  @override
  State<TransferCard> createState() => _TransferCardState();
}

class _TransferCardState extends State<TransferCard> {
  bool hovered = false, focused = false, touch = false;

  @override
  Widget build(BuildContext context) {
    final colors = context.colorScheme;
    final base = SurfaceLevel.card.colorOf(colors);
    final reveal =
        hovered ||
        focused ||
        touch ||
        MediaQuery.accessibleNavigationOf(context);
    final details = Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (widget.body case final body?)
          Padding(padding: const EdgeInsets.only(top: 12), child: body),
        if (widget.actions.isNotEmpty)
          Padding(
            padding: const EdgeInsets.only(top: 14),
            child: Wrap(
              spacing: 8,
              runSpacing: 8,
              alignment: WrapAlignment.end,
              children: widget.actions,
            ),
          ),
      ],
    );
    final card = Card(
      inert: true,
      isError: widget.failed,
      fill: hovered ? colors.hoveredFill(base) : base,
      padding: const EdgeInsets.all(16),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          _Header(card: widget, reveal: reveal),
          if (Motion.fadesOnly(context))
            details
          else
            MotionSize(
              duration: const Duration(milliseconds: 210),
              child: details,
            ),
        ],
      ),
    );
    return MouseRegion(
      onEnter: (_) => setState(() {
        hovered = true;
        touch = false;
      }),
      onExit: (_) => setState(() => hovered = false),
      child: Listener(
        onPointerDown: (event) {
          if (event.kind == PointerDeviceKind.touch && !touch) {
            setState(() => touch = true);
          }
        },
        child: Focus(
          canRequestFocus: false,
          onFocusChange: (value) => setState(() => focused = value),
          child: ErrorPalette(enabled: widget.failed, child: card),
        ),
      ),
    );
  }
}

class _Header extends StatelessWidget {
  const _Header({required this.card, required this.reveal});
  final TransferCard card;
  final bool reveal;

  Widget _status(BuildContext context) {
    final style = context.listSubtitleStyle;
    final status = MarqueeLine(card.status, style: style);
    final count = card.count;
    if (count == null) return status;
    return LayoutBuilder(
      builder: (context, bounds) => Row(
        spacing: 8,
        children: [
          Expanded(child: status),
          ConstrainedBox(
            constraints: BoxConstraints(maxWidth: bounds.maxWidth * .65),
            child: MarqueeLine(
              count,
              style: style.copyWith(fontWeight: FontWeight.w600),
            ),
          ),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final colors = context.colorScheme;
    final duration = Motion.fadesOnly(context)
        ? const Duration(milliseconds: 100)
        : context.motionDuration(const Duration(milliseconds: 140));
    Widget command(String label, Glyph icon, VoidCallback action) => IconButton(
      key: ValueKey(label),
      tooltip: label,
      style: ButtonStyle.from(
        foregroundColor: colors.onSurfaceVariant,
        minimumSize: const Size.square(32),
        padding: EdgeInsets.zero,
      ),
      icon: GlyphIcon(icon, size: 16),
      onPressed: action,
    );
    final commands = IgnorePointer(
      ignoring: !reveal,
      child: AnimatedOpacity(
        key: ValueKey(duration),
        opacity: reveal ? 1 : 0,
        duration: duration,
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            if (card.onPause case final pause?)
              command(t.common.pause, Tabler.playerPause, pause),
            if (card.onCancel case final cancel?)
              command(t.common.cancel, Tabler.x, cancel),
            command(t.common.details, Tabler.infoCircle, card.onDetails),
          ],
        ),
      ),
    );
    return Row(
      spacing: 12,
      children: [
        ClipRRect(
          borderRadius: BorderRadius.circular(13),
          child: SizedBox.square(
            dimension: TransferCard.iconSize,
            child: card.icon,
          ),
        ),
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Row(
                spacing: 8,
                children: [
                  Expanded(
                    child: MarqueeLine(
                      card.title,
                      style: context.listTitleStyle.copyWith(
                        fontWeight: FontWeight.w600,
                      ),
                    ),
                  ),
                  commands,
                ],
              ),
              _status(context),
            ],
          ),
        ),
      ],
    );
  }
}

class TransferAction extends StatelessWidget {
  const TransferAction(
    this.label,
    this.icon, {
    super.key,
    required this.onPressed,
    this.secondary = false,
  });
  final String label;
  final Glyph icon;
  final VoidCallback? onPressed;
  final bool secondary;

  @override
  Widget build(BuildContext context) {
    final colors = context.colorScheme;
    return FilledButton.icon(
      onPressed: onPressed,
      style: ButtonStyle.from(
        minimumSize: const Size(0, 36),
        padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 6),
        backgroundColor: secondary ? colors.secondaryContainer : null,
        foregroundColor: secondary ? colors.onSecondaryContainer : null,
      ),
      icon: GlyphIcon(icon, size: 14),
      label: Text(label, maxLines: 1, overflow: TextOverflow.ellipsis),
    );
  }
}
