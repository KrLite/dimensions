part of 'main.dart';

class _Gallery extends StatefulWidget {
  const _Gallery({required this.row, required this.onCover});
  final Instance row;
  final Future<void> Function(String) onCover;

  @override
  State<_Gallery> createState() => _GalleryState();
}

class _GalleryState extends State<_Gallery> {
  late Future<List<String>> photos;

  @override
  void initState() {
    super.initState();
    load();
  }

  void load() {
    photos = listScreenshots(preview: _preview, id: widget.row.id);
  }

  Future<void> folder() async {
    try {
      await openFolder(preview: _preview, id: widget.row.id, screenshots: true);
    } catch (e) {
      if (!mounted) return;
      await showFloatingDialog<void>(
        context: context,
        child: AlertDialog(
          title: t.gallery.folderOpenFailed,
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context),
              child: Text(t.common.close),
            ),
          ],
          child: Text(_message(e)),
        ),
      );
    }
  }

  Future<void> view(List<String> paths, int index) {
    final gallery = ModalRoute.of<void>(context)!;
    final duration = context.motionDuration(const Duration(milliseconds: 180));
    return Navigator.push<void>(
      context,
      PageRouteBuilder<void>(
        transitionDuration: duration,
        reverseTransitionDuration: duration,
        pageBuilder: (_, _, _) => Theme(
          data: ThemeData(brightness: Brightness.dark),
          child: _PhotoViewer(
            paths: paths,
            initial: index,
            gallery: gallery,
            onCover: widget.onCover,
          ),
        ),
        transitionsBuilder: (_, animation, _, child) {
          final motion = photoMotion(animation, toHome: !gallery.isActive);
          return FadeTransition(
            opacity: motion.opacity,
            child: ScaleTransition(scale: motion.scale, child: child),
          );
        },
      ),
    );
  }

  Widget grid(BuildContext context, AsyncSnapshot<List<String>> snapshot) {
    if (snapshot.connectionState != ConnectionState.done) {
      return Center(
        child: ActivityIndicator(
          size: 22,
          semanticLabel: t.gallery.loadingScreenshots,
        ),
      );
    }
    if (snapshot.error case final error?) {
      return Center(
        child: SingleChildScrollView(
          child: Column(
            children: [
              Text(_message(error), textAlign: TextAlign.center),
              TextButton(
                onPressed: () => setState(load),
                child: Text(t.common.retry),
              ),
            ],
          ),
        ),
      );
    }
    final paths = snapshot.requireData;
    if (paths.isEmpty) {
      return Center(child: Text(t.gallery.noScreenshotsYet));
    }
    final width = (260 * MediaQuery.devicePixelRatioOf(context)).ceil();
    return GridView.builder(
      gridDelegate: const SliverGridDelegateWithMaxCrossAxisExtent(
        maxCrossAxisExtent: 260,
        childAspectRatio: 16 / 9,
        mainAxisSpacing: 8,
        crossAxisSpacing: 8,
      ),
      itemCount: paths.length,
      itemBuilder: (context, index) {
        final path = paths[index];
        return PressSurface(
          shape: AppShape.all(12),
          fill: context.colorScheme.surfaceContainerHigh,
          look: PressLook.tint,
          clipsChild: true,
          childFills: true,
          onPressed: () => view(paths, index),
          child: Image(
            image: ResizeImage(
              FileImage(File(path)),
              width: width,
              height: width,
              policy: ResizeImagePolicy.fit,
            ),
            semanticLabel: photoName(path),
            fit: BoxFit.cover,
            errorBuilder: (_, _, _) => Center(
              child: Text(
                photoName(path),
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
              ),
            ),
          ),
        );
      },
    );
  }

  @override
  Widget build(BuildContext context) {
    void close() => Navigator.pop(context);
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.escape, includeRepeats: false):
            close,
      },
      child: Focus(
        autofocus: true,
        child: Center(
          child: Padding(
            padding: const EdgeInsets.all(24),
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 1080, maxHeight: 720),
              child: Surface(
                color: context.surfaceLevel.colorOf(context.colorScheme),
                shape: AppShape.all(AppCorner.alert),
                child: Padding(
                  padding: const EdgeInsets.fromLTRB(20, 12, 20, 20),
                  child: Column(
                    spacing: 10,
                    children: [
                      Row(
                        children: [
                          Expanded(
                            child: Text(
                              t.common.screenshots,
                              style: AppTextStyle.headline.of(context),
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                            ),
                          ),
                          TextButton(
                            onPressed: folder,
                            child: Text(t.common.openFolder),
                          ),
                          TextButton(
                            onPressed: close,
                            child: Text(t.common.close),
                          ),
                        ],
                      ),
                      Expanded(
                        child: FutureBuilder(future: photos, builder: grid),
                      ),
                    ],
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

String photoName(String path) =>
    path.substring(path.lastIndexOf(Platform.pathSeparator) + 1);

int? photoStep(int index, int delta, int count) {
  final next = index + delta;
  return next >= 0 && next < count ? next : null;
}

({Animation<double> opacity, Animation<double> scale}) photoMotion(
  Animation<double> animation, {
  required bool toHome,
}) {
  if (toHome) {
    return (
      opacity: animation.drive(CurveTween(curve: Curves.easeInOut)),
      scale: kAlwaysCompleteAnimation,
    );
  }
  final progress = animation.drive(CurveTween(curve: Curves.easeOutCubic));
  return (
    opacity: progress,
    scale: progress.drive(Tween(begin: 0.96, end: 1.0)),
  );
}

class _PhotoViewer extends StatefulWidget {
  const _PhotoViewer({
    required this.paths,
    required this.initial,
    required this.gallery,
    required this.onCover,
  });
  final List<String> paths;
  final int initial;
  final ModalRoute<void> gallery;
  final Future<void> Function(String) onCover;

  @override
  State<_PhotoViewer> createState() => _PhotoViewerState();
}

class _PhotoViewerState extends State<_PhotoViewer> {
  late int index = widget.initial;
  bool saving = false;
  String? failure;

  Future<void> save(String path) async {
    if (saving) return;
    setState(() {
      saving = true;
      failure = null;
    });
    try {
      await widget.onCover(path);
    } catch (error) {
      if (!mounted) return;
      setState(() {
        saving = false;
        failure = _message(error);
      });
      return;
    }
    if (!mounted || ModalRoute.isCurrentOf(context) != true) return;
    // Remove the grid and its scrim under the opaque viewer before fading it.
    Navigator.of(context)
      ..removeRoute(widget.gallery)
      ..pop();
  }

  @override
  Widget build(BuildContext context) {
    final path = widget.paths[index];
    final count = widget.paths.length;
    void back() {
      if (!saving) Navigator.pop(context);
    }

    VoidCallback? step(int delta) {
      if (saving) return null;
      final next = photoStep(index, delta, count);
      if (next == null) return null;
      return () => setState(() {
        index = next;
        failure = null;
      });
    }

    final previous = step(-1);
    final next = step(1);

    Widget frame(Widget photo, bool ready) => Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Expanded(child: photo),
        if (failure case final message?)
          Semantics(
            liveRegion: true,
            child: Text(
              message,
              maxLines: 2,
              overflow: TextOverflow.ellipsis,
              textAlign: TextAlign.center,
            ),
          ),
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 8),
          child: Row(
            children: [
              Expanded(
                child: Align(
                  alignment: Alignment.centerLeft,
                  child: TextButton(
                    onPressed: saving ? null : back,
                    child: Text(t.common.back),
                  ),
                ),
              ),
              if (count > 1) ...[
                IconButton(
                  tooltip: t.gallery.previousScreenshot,
                  onPressed: previous,
                  icon: const Text(
                    '‹',
                    style: TextStyle(fontSize: 26, height: 1),
                  ),
                ),
                Semantics(
                  liveRegion: true,
                  child: Text('${index + 1} / $count'),
                ),
                IconButton(
                  tooltip: t.gallery.nextScreenshot,
                  onPressed: next,
                  icon: const Text(
                    '›',
                    style: TextStyle(fontSize: 26, height: 1),
                  ),
                ),
              ],
              Expanded(
                child: Align(
                  alignment: Alignment.centerRight,
                  child: FilledButton(
                    key: ValueKey(ready && !saving),
                    onPressed: ready && !saving ? () => save(path) : null,
                    child: Text(
                      saving ? t.gallery.saving : t.gallery.setAsCover,
                    ),
                  ),
                ),
              ),
            ],
          ),
        ),
      ],
    );

    return PopScope<void>(
      canPop: !saving,
      child: CallbackShortcuts(
        bindings: {
          const SingleActivator(
            LogicalKeyboardKey.escape,
            includeRepeats: false,
          ): back,
          const SingleActivator(LogicalKeyboardKey.arrowLeft): ?previous,
          const SingleActivator(LogicalKeyboardKey.arrowRight): ?next,
        },
        child: Focus(
          autofocus: true,
          child: Surface(
            color: const Color(0xff000000),
            child: SafeArea(
              child: Image.file(
                File(path),
                fit: BoxFit.contain,
                semanticLabel: photoName(path),
                frameBuilder: (_, photo, number, _) => frame(
                  number == null
                      ? Center(
                          child: ActivityIndicator(
                            size: 22,
                            semanticLabel: t.gallery.loadingScreenshot,
                          ),
                        )
                      : photo,
                  number != null,
                ),
                errorBuilder: (_, _, _) => frame(
                  Center(child: Text(t.gallery.screenshotLoadFailed)),
                  false,
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}
