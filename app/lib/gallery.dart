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
      await showAppDialog<void>(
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
    final onCover = widget.onCover;
    late final _PhotoRoute route;
    route = _PhotoRoute(
      duration: _photoDuration(context),
      pageBuilder: (_, _, _) => Theme(
        data: appTheme(Brightness.dark, seed: _currentSeed(_preferences.value)),
        child: _PhotoViewer(
          paths: paths,
          initial: index,
          onCover: (path) async {
            await onCover(path);
            route.toHome = true;
          },
        ),
      ),
    );
    return Navigator.push<void>(context, route);
  }

  Widget grid(BuildContext context, AsyncSnapshot<List<String>> snapshot) {
    if (snapshot.connectionState != ConnectionState.done) {
      return Center(
        child: TickerMode(
          enabled: !context.disableAnimations && !Motion.fadesOnly(context),
          child: AppActivity(
            size: 22,
            semanticLabel: t.gallery.loadingScreenshots,
          ),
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
      return EmptyState(
        t.gallery.noScreenshotsYet,
        icon: const Glyph([
          GlyphBox(3, 4, 21, 20, 3, role: GlyphRole.line),
          GlyphCircle(8, 9, 1.5, role: GlyphRole.line),
          GlyphPath('M5 19 L14 10 L21 17', role: GlyphRole.line),
        ]),
      );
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
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    spacing: 8,
    children: [
      Wrap(
        alignment: WrapAlignment.end,
        children: [
          TextButton(
            onPressed: () => setState(load),
            child: Text(t.common.refresh),
          ),
          TextButton(onPressed: folder, child: Text(t.common.openFolder)),
        ],
      ),
      Expanded(
        child: FutureBuilder(future: photos, builder: grid),
      ),
    ],
  );
}

String photoName(String path) =>
    path.substring(path.lastIndexOf(Platform.pathSeparator) + 1);

int? photoStep(int index, int delta, int count) {
  final next = index + delta;
  return next >= 0 && next < count ? next : null;
}

Duration _photoDuration(BuildContext context) => Motion.fadesOnly(context)
    ? const Duration(milliseconds: 100)
    : context.motionDuration(const Duration(milliseconds: 180));

class _PhotoRoute extends PageRouteBuilder<void> {
  _PhotoRoute({required Duration duration, required super.pageBuilder})
    : super(transitionDuration: duration, reverseTransitionDuration: duration);

  bool toHome = false;

  @override
  Widget buildTransitions(
    BuildContext context,
    Animation<double> animation,
    Animation<double> secondaryAnimation,
    Widget child,
  ) {
    final duration = _photoDuration(context);
    final clock = controller!;
    if (clock.duration != duration) {
      clock.duration = clock.reverseDuration = duration;
      if (clock.isAnimating) {
        // Completing a route can remove overlay entries; do it outside build.
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (context.mounted && clock.isAnimating) {
            clock.value = clock.status == AnimationStatus.reverse ? 0 : 1;
          }
        });
      }
    }
    final motion = duration == Duration.zero
        ? (
            opacity: animation.isForwardOrCompleted
                ? kAlwaysCompleteAnimation
                : kAlwaysDismissedAnimation,
            scale: kAlwaysCompleteAnimation,
          )
        : photoMotion(animation, toHome: toHome || Motion.fadesOnly(context));
    return FadeTransition(
      opacity: motion.opacity,
      child: ScaleTransition(scale: motion.scale, child: child),
    );
  }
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
    required this.onCover,
  });
  final List<String> paths;
  final int initial;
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
    Navigator.pop(context);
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
                          child: TickerMode(
                            enabled:
                                !context.disableAnimations &&
                                !Motion.fadesOnly(context),
                            child: AppActivity(
                              size: 22,
                              semanticLabel: t.gallery.loadingScreenshot,
                            ),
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
