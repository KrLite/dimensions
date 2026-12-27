part of 'main.dart';

class _Gallery extends StatefulWidget {
  const _Gallery({required this.row});
  final Instance row;

  @override
  State<_Gallery> createState() => _GalleryState();
}

class _GalleryState extends State<_Gallery> {
  late Future<List<String>> photos;

  @override
  void initState() {
    super.initState();
    assert(_testGallery());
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
          title: tr('Could not open folder', '无法打开文件夹'),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context),
              child: Text(tr('Close', '关闭')),
            ),
          ],
          child: Text(_message(e)),
        ),
      );
    }
  }

  Future<void> view(List<String> paths, int index) async {
    final duration = context.motionDuration(const Duration(milliseconds: 180));
    final cover = await Navigator.push<String>(
      context,
      PageRouteBuilder<String>(
        transitionDuration: duration,
        reverseTransitionDuration: duration,
        pageBuilder: (_, _, _) => Theme(
          data: ThemeData(brightness: Brightness.dark),
          child: _PhotoViewer(paths: paths, initial: index),
        ),
        transitionsBuilder: (_, animation, _, child) {
          final progress = animation.drive(
            CurveTween(curve: Curves.easeOutCubic),
          );
          return FadeTransition(
            opacity: progress,
            child: ScaleTransition(
              scale: progress.drive(Tween(begin: 0.96, end: 1.0)),
              child: child,
            ),
          );
        },
      ),
    );
    if (mounted && cover != null) Navigator.pop(context, cover);
  }

  Widget grid(BuildContext context, AsyncSnapshot<List<String>> snapshot) {
    if (snapshot.connectionState != ConnectionState.done) {
      return Center(
        child: ActivityIndicator(
          size: 22,
          semanticLabel: tr('Loading screenshots', '正在读取截图'),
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
                child: Text(tr('Retry', '重试')),
              ),
            ],
          ),
        ),
      );
    }
    final paths = snapshot.requireData;
    if (paths.isEmpty) {
      return Center(child: Text(tr('No screenshots yet', '暂无截图')));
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
            semanticLabel: _photoName(path),
            fit: BoxFit.cover,
            errorBuilder: (_, _, _) => Center(
              child: Text(
                _photoName(path),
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
                              tr('Screenshots', '游戏截图'),
                              style: AppTextStyle.headline.of(context),
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                            ),
                          ),
                          TextButton(
                            onPressed: folder,
                            child: Text(tr('Open Folder', '打开文件夹')),
                          ),
                          TextButton(
                            onPressed: close,
                            child: Text(tr('Close', '关闭')),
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

String _photoName(String path) =>
    path.substring(path.lastIndexOf(Platform.pathSeparator) + 1);

int? _photoStep(int index, int delta, int count) {
  final next = index + delta;
  return next >= 0 && next < count ? next : null;
}

bool _testGallery() {
  assert(_photoStep(0, -1, 1) == null && _photoStep(0, 1, 1) == null);
  assert(_photoStep(1, 1, 3) == 2 && _photoStep(2, 1, 3) == null);
  assert(_photoStep(1, -1, 3) == 0 && _photoStep(0, -1, 3) == null);
  assert(
    _photoName('screenshots${Platform.pathSeparator}山谷 (2).png') ==
        '山谷 (2).png',
  );
  return true;
}

class _PhotoViewer extends StatefulWidget {
  const _PhotoViewer({required this.paths, required this.initial});
  final List<String> paths;
  final int initial;

  @override
  State<_PhotoViewer> createState() => _PhotoViewerState();
}

class _PhotoViewerState extends State<_PhotoViewer> {
  late int index = widget.initial;

  @override
  Widget build(BuildContext context) {
    final path = widget.paths[index];
    final count = widget.paths.length;
    void back() => Navigator.pop(context);
    VoidCallback? step(int delta) {
      final next = _photoStep(index, delta, count);
      return next == null ? null : () => setState(() => index = next);
    }

    final previous = step(-1);
    final next = step(1);

    Widget frame(Widget photo, bool ready) => Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Expanded(child: photo),
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 8),
          child: Row(
            children: [
              Expanded(
                child: Align(
                  alignment: Alignment.centerLeft,
                  child: TextButton(
                    onPressed: back,
                    child: Text(tr('Back', '返回')),
                  ),
                ),
              ),
              if (count > 1) ...[
                IconButton(
                  tooltip: tr('Previous screenshot', '上一张'),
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
                  tooltip: tr('Next screenshot', '下一张'),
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
                    key: ValueKey(ready),
                    onPressed: ready
                        ? () => Navigator.pop(context, path)
                        : null,
                    child: Text(tr('Set as Cover', '设为封面')),
                  ),
                ),
              ),
            ],
          ),
        ),
      ],
    );

    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.escape, includeRepeats: false):
            back,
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
              semanticLabel: _photoName(path),
              frameBuilder: (_, photo, number, _) => frame(
                number == null
                    ? Center(
                        child: ActivityIndicator(
                          size: 22,
                          semanticLabel: tr('Loading screenshot', '正在读取截图'),
                        ),
                      )
                    : photo,
                number != null,
              ),
              errorBuilder: (_, _, _) => frame(
                Center(child: Text(tr('Could not load screenshot', '无法读取截图'))),
                false,
              ),
            ),
          ),
        ),
      ),
    );
  }
}
