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

// Retain the library tree (including folded groups and precise scroll offsets)
// but stop its animations, semantics and input while the work surface is open.
class _InspectorDeck extends StatefulWidget {
  const _InspectorDeck({required this.library, required this.page});
  final Widget library;
  final Widget? page;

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
    Widget layer(Widget child, bool front) {
      final enabled = front == (widget.page != null);
      return AnimatedBuilder(
        animation: controller,
        child: IgnorePointer(
          ignoring: !enabled,
          child: ExcludeFocus(excluding: !enabled, child: child),
        ),
        builder: (context, body) {
          final progress = Curves.easeInOutCubic.transform(controller.value);
          final offstage = front
              ? controller.isDismissed
              : controller.isCompleted;
          return Offstage(
            offstage: offstage,
            child: TickerMode(
              enabled: !offstage,
              child: FractionalTranslation(
                translation: Offset(fade ? 0 : (front ? 1 : 0) - progress, 0),
                child: Opacity(
                  opacity: fade ? (front ? progress : 1 - progress) : 1,
                  child: body,
                ),
              ),
            ),
          );
        },
      );
    }

    return Stack(
      fit: StackFit.expand,
      clipBehavior: Clip.none,
      children: [
        layer(widget.library, false),
        if (page case final content?) layer(_LibrarySwap(child: content), true),
      ],
    );
  }
}
