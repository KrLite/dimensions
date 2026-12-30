part of 'main.dart';

Future<void> _applyCover(Instance row, String? path) async {
  await pendingWrites.run(
    () => setCover(preview: _preview, id: row.id, path: path),
  );
  if (row.coverPath case final old?) await FileImage(File(old)).evict();
}

extension _LibraryWorkspace on _LibraryState {
  Widget workspacePage(Instance row, _Tab page) {
    final (title, body) = switch (page) {
      _Tab.logs => (
        t.library.logs,
        _Logs(
          key: logViewer,
          row: row,
          locked: widget.locked,
          submit: widget.submit,
        ),
      ),
      _Tab.worlds => (
        t.library.worlds,
        _Worlds(
          key: ValueKey(row.id),
          row: row,
          rows: widget.rows,
          locked: widget.locked,
        ),
      ),
      _Tab.photos => (
        t.common.screenshots,
        _Gallery(
          row: row,
          onCover: (path) async {
            await _applyCover(row, path);
            if (mounted) await widget.onChange();
          },
        ),
      ),
      _Tab.mods => (
        t.library.mods,
        ModsPanel(
          key: ValueKey(widget.modRevision),
          submit: widget.submit,
          visible: widget.visible,
          instance: row,
          preview: _preview,
          locked: widget.locked,
        ),
      ),
      _Tab.packs => (
        t.library.packs,
        _Packs(key: ValueKey(row.id), row: row, locked: widget.locked),
      ),
      _Tab.settings => throw StateError('Settings stay in the inspector'),
    };
    return Column(
      key: ValueKey((row.id, page)),
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: 12,
      children: [
        Row(
          spacing: 8,
          children: [
            IconButton(
              tooltip: t.library.backToLibrary,
              onPressed: () => showWorkspace(null),
              icon: const GlyphIcon(Tabler.arrowLeft, size: 20),
            ),
            Expanded(
              child: TooltipLabel(
                title,
                maxLines: 1,
                style: AppTextStyle.headline.of(context),
              ),
            ),
          ],
        ),
        Expanded(child: body),
      ],
    );
  }
}

// Keep the moving list out of the translucent inspector, but let controls
// and shadows paint through the padding up to the window edge.
class _DeckClip extends CustomClipper<Rect> {
  const _DeckClip();

  @override
  Rect getClip(Size size) =>
      Rect.fromLTRB(-16, -8, size.width + 16, size.height);

  @override
  Rect getApproximateClipRect(Size size) => getClip(size);

  @override
  bool shouldReclip(_DeckClip oldClipper) => false;
}

// Retain the library tree (including folded groups and precise scroll offsets)
// but stop its animations, semantics and input while the work surface is open.
class _InspectorDeck extends StatefulWidget {
  const _InspectorDeck({
    required this.library,
    required this.page,
    required this.pageWidth,
  });
  final Widget library;
  final Widget? page;
  final double pageWidth;

  @override
  State<_InspectorDeck> createState() => _InspectorDeckState();
}

class _InspectorDeckState extends State<_InspectorDeck>
    with SingleTickerProviderStateMixin {
  late final controller = AnimationController(
    vsync: this,
    value: widget.page == null ? 0 : 1,
  );
  late Widget? page = widget.page;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (controller.isAnimating &&
        controller.duration != _libraryDuration(context)) {
      controller.value = widget.page == null ? 0 : 1;
      page = widget.page;
    }
  }

  @override
  void didUpdateWidget(_InspectorDeck oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.page != null) page = widget.page;
    if ((widget.page == null) == (oldWidget.page == null)) return;
    controller.duration = _libraryDuration(context);
    if (controller.duration == Duration.zero) {
      page = widget.page;
      controller.value = page == null ? 0 : 1;
    } else if (widget.page != null) {
      controller.forward();
    } else {
      controller.reverse().whenComplete(() {
        if (mounted && widget.page == null) setState(() => page = null);
      });
    }
  }

  @override
  void dispose() {
    controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final fade = Motion.fadesOnly(context);
    final open = widget.page != null;
    Widget layer(Widget child, bool front) {
      final inactive = front != open;
      return AnimatedBuilder(
        animation: controller,
        child: ExcludeSemantics(
          excluding: inactive,
          child: IgnorePointer(
            ignoring: inactive,
            child: ExcludeFocus(
              excluding: inactive,
              child: RepaintBoundary(child: child),
            ),
          ),
        ),
        builder: (context, body) {
          final progress = Curves.easeInOutCubic.transform(controller.value);
          final amount = front ? progress : 1 - progress;
          // Travel past the window gutter. The outgoing page keeps its original
          // width even when the inspector and workspace close together.
          final distance = (widget.pageWidth + 16) * (front ? 1 : -1);
          final dx = fade ? 0.0 : distance * (1 - amount);
          final slide = Transform.translate(
            offset: Offset(dx, 0),
            child: Opacity(opacity: fade ? amount : 1, child: body),
          );
          return Offstage(
            offstage: amount == 0,
            child: TickerMode(
              enabled: amount > 0,
              child: front ? slide : InspectorEdge(travel: -dx, child: slide),
            ),
          );
        },
      );
    }

    return ClipRect(
      clipper: const _DeckClip(),
      clipBehavior: page == null ? Clip.none : Clip.hardEdge,
      child: Stack(
        fit: StackFit.expand,
        clipBehavior: Clip.none,
        children: [
          layer(widget.library, false),
          if (page case final content?)
            Positioned(
              right: 0,
              top: 0,
              bottom: 0,
              width: widget.pageWidth,
              child: layer(_LibrarySwap(child: content), true),
            ),
        ],
      ),
    );
  }
}
