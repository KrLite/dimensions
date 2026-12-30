part of 'main.dart';

class GradleRun {
  GradleRun(this.task);

  final String task;
  String? id;
  bool stopping = false;
  bool finished = false;
  bool success = false;
  bool cancelled = false;
  String? error;
  LogTail log = LogTail(
    const SessionReport(text: '', culprit: -1, advice: '', issues: []),
    live: true,
  );

  // Gradle terminates each output line, including the last one, with a newline.
  int get lineCount =>
      log.lines.length - (log.report.text.endsWith('\n') ? 1 : 0);

  String label(int count) {
    if (task.isEmpty) {
      if (!finished) return t.projects.discoveringTasks;
      if (cancelled) return t.projects.discoveryStopped;
      if (!success) return t.projects.discoveryFailed;
      if (count == 0) return t.projects.noTasksFound;
      return t.projects.taskCount(count: count);
    }
    if (!finished) return t.projects.runningTask(task: task);
    if (cancelled) return t.projects.taskStopped(task: task);
    return success
        ? t.projects.taskSucceeded(task: task)
        : t.projects.taskFailed(task: task);
  }
}

// A grant belongs to one inspection, never to a path in a history of projects.
class GradleSession extends ChangeNotifier {
  GradleSession(this.project, List<RecentProject> projects)
    : root = Directory(project.root).absolute.path {
    final saved = _saved(projects);
    javaHome = saved?.javaHome ?? '';
    recent = saved?.tasks ?? const [];
  }

  final GradleProject project;
  final String root;
  late String javaHome;
  late List<String> recent;
  bool trusted = false;
  GradleRun? job;
  Timer? _timer;
  Completer<void>? _waiting;
  bool _disposed = false;

  final search = TextEditingController();
  List<String> tasks = const [];
  List<String> _ordered = const [];
  List<String> visible = const [];
  String _query = '';

  bool get busy => job?.finished == false;
  bool canRun(String task) =>
      trusted && !busy && (task.isEmpty || tasks.contains(task));

  RecentProject? _saved(List<RecentProject> projects) =>
      projects.where((p) => p.root == root).firstOrNull;

  void _orderTasks() {
    // History can rank a discovered task, never introduce one.
    if (recent.isEmpty || tasks.isEmpty) {
      _ordered = tasks;
    } else {
      final remaining = tasks.toSet();
      _ordered = [
        for (final task in recent)
          if (remaining.remove(task)) task,
        ...remaining,
      ];
    }
    if (tasks.isEmpty) search.clear();
    filter(tasks.isEmpty ? '' : _query);
  }

  Future<void> remember([String task = '']) async {
    await pendingWrites.run(
      () => rememberProject(
        preview: _preview,
        root: root,
        javaHome: javaHome,
        task: task,
      ),
    );
    if (task.isEmpty || recent.firstOrNull == task || _disposed) return;
    final projects = await recentProjects(preview: _preview);
    if (_disposed) return;
    recent = _saved(projects)?.tasks ?? const [];
    _orderTasks();
  }

  void filter(String text) {
    _query = text.trim().toLowerCase();
    visible = _query.isEmpty
        ? _ordered
        : _ordered
              .where((t) => t.toLowerCase().contains(_query))
              .toList(growable: false);
  }

  Future<void> run(String task) async {
    if (!canRun(task)) return;
    final current = job = GradleRun(task);
    notifyListeners();
    try {
      current.id = await startGradle(
        root: root,
        task: task,
        javaHome: javaHome,
        wrapper: project.wrapper,
      );
    } catch (e) {
      current.error = _message(e);
      _finish(current);
      return;
    }
    // Stop and disposal can both arrive before the bridge returns the job ID.
    if (current.stopping) unawaited(_cancel(current));
    if (_watching) _schedule(current);
    if (task.isNotEmpty) await remember(task);
  }

  bool get _watching => !_disposed || _waiting != null;

  void _schedule(GradleRun current) {
    _timer = Timer(const Duration(milliseconds: 500), () => _poll(current));
  }

  Future<void> _poll(GradleRun current) async {
    final GradleStatus status;
    try {
      status = await gradleStatus(id: current.id!);
    } catch (e, stack) {
      if (!_watching) return;
      // The bridge rejects IDs that are no longer available.
      current.error = _message(e);
      _waiting?.completeError(e, stack);
      _waiting = null;
      _finish(current);
      return;
    }
    if (!_watching) return;
    accept(current, status);
    if (!status.finished) _schedule(current);
  }

  void accept(GradleRun current, GradleStatus status) {
    final log = current.log.advance(
      SessionReport(
        text: status.output,
        culprit: status.culprit,
        advice: status.advice,
        diagnosticCode: status.diagnosticCode,
        issues: const [],
      ),
      atBottom: true,
    );
    final changed = log != current.log;
    current.log = log;
    if (status.finished) {
      current.cancelled = status.cancelled;
      current.success = status.success && !status.cancelled;
      current.error = null;
      if (!_disposed && current.task.isEmpty && current.success) {
        tasks = status.tasks;
        _orderTasks();
      }
      _finish(current);
    } else if (changed && !_disposed) {
      notifyListeners();
    }
  }

  void _finish(GradleRun current) {
    current.finished = true;
    _waiting?.complete();
    _waiting = null;
    if (!_disposed) notifyListeners();
  }

  Future<void> stop() {
    if (!busy) return Future.value();
    final waiter = _waiting ??= Completer<void>();
    _requestStop(job!);
    return waiter.future;
  }

  void _requestStop(GradleRun current) {
    if (current.stopping) return;
    current.stopping = true;
    current.error = null;
    if (current.id != null) unawaited(_cancel(current));
    if (!_disposed) notifyListeners();
  }

  Future<void> _cancel(GradleRun current) async {
    try {
      await cancelGradle(id: current.id!);
    } catch (e, stack) {
      if (current.finished) return;
      current.stopping = false;
      current.error = _message(e);
      _waiting?.completeError(e, stack);
      _waiting = null;
      if (!_disposed) notifyListeners();
    }
  }

  @override
  void dispose() {
    _disposed = true;
    // Only an explicit stop has a caller waiting for the terminal snapshot.
    if (_waiting == null) _timer?.cancel();
    if (busy) _requestStop(job!);
    search.dispose();
    super.dispose();
  }
}

class _Projects extends StatefulWidget {
  const _Projects({super.key});

  @override
  State<_Projects> createState() => _ProjectsState();
}

class _ProjectsState extends State<_Projects> {
  GradleSession? session;
  Future<List<RecentProject>>? history = recentProjects(preview: _preview);
  bool choosing = false;
  final scroll = ScrollController(keepScrollOffset: false);

  bool get busy => session?.busy ?? false;
  bool get locked => choosing || busy;
  Future<void> stop() => session?.stop() ?? Future.value();

  @override
  void dispose() {
    session?.dispose();
    scroll.dispose();
    super.dispose();
  }

  Future<void> update(Future<void> Function() action) async {
    if (locked) return;
    setState(() => choosing = true);
    try {
      await action();
    } catch (e) {
      if (mounted) {
        BannerHost.maybeOf(context)
            ?.show(_message(e), level: BannerLevel.error);
      }
    } finally {
      if (mounted) setState(() => choosing = false);
    }
  }

  void browse() => setState(() => history = recentProjects(preview: _preview));

  Future<void> open(List<RecentProject> projects, [String? root]) =>
      update(() async {
        final path =
            root ??
            await getDirectoryPath(
              confirmButtonText: t.projects.openGradleProject,
              canCreateDirectories: false,
            );
        if (path == null || !mounted) return;
        final project = await inspectProject(path: path);
        if (!mounted) return;
        session?.dispose();
        history = null;
        final target = session = GradleSession(project, projects);
        if (target._saved(projects) == null) await target.remember();
      });

  Future<void> forget(String root) => update(() async {
    await pendingWrites.run(() => forgetProject(preview: _preview, root: root));
    if (!mounted) return;
    if (session?.root == root) {
      session!.dispose();
      session = null;
    }
    browse();
  });

  Future<void> jdk(GradleSession target, {bool reset = false}) =>
      update(() async {
        final path = reset
            ? ''
            : await getDirectoryPath(
                confirmButtonText: t.common.chooseJdk,
                canCreateDirectories: false,
              );
        if (path == null || !mounted || path == target.javaHome) return;
        target.javaHome = path;
        await target.remember();
      });

  Future<void> run(GradleSession target, String task) async {
    if (locked || target != session) return;
    if (!target.trusted) {
      setState(() => choosing = true);
      final trust = await showAppDialog<bool>(
        context: context,
        child: AlertDialog(
          title: t.projects.confirmTrust,
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: Text(t.common.cancel),
            ),
            TextButton(
              onPressed: () => Navigator.pop(context, true),
              child: Text(t.projects.trustDiscover),
            ),
          ],
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            spacing: 10,
            children: [
              Text(
                target.root,
                style: const TextStyle(fontFamily: 'monospace'),
              ),
              Text(t.projects.trustWarning),
            ],
          ),
        ),
      );
      if (!mounted || session != target) return;
      setState(() => choosing = false);
      if (trust != true) return;
      target.trusted = true;
    }
    await update(() => target.run(task));
  }

  Widget header(GradleSession target, double width) {
    final info = target.project;
    final home = target.javaHome;
    return Row(
      children: [
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              TooltipLabel(
                info.name,
                maxLines: 1,
                style: AppTextStyle.title3.of(context, emphasized: true),
              ),
              TooltipLabel(
                [
                  if (info.environments.isNotEmpty)
                    info.environments.join(', '),
                  target.root,
                ].join('\n'),
                maxLines: 2,
                style: context.listCaptionStyle,
              ),
            ],
          ),
        ),
        TextButton(
          key: ValueKey(('project', locked)),
          onPressed: locked ? null : browse,
          child: Text(t.projects.changeJdk),
        ),
        ConstrainedBox(
          constraints: BoxConstraints(maxWidth: width * .4),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Flexible(
                child: TextButton(
                  key: ValueKey(('jdk', locked)),
                  onPressed: locked ? null : () => jdk(target),
                  child: TooltipLabel(
                    home.isEmpty ? t.projects.systemJdk : 'JDK: $home',
                    maxLines: 1,
                  ),
                ),
              ),
              if (home.isNotEmpty)
                IconButton(
                  key: ValueKey(locked),
                  tooltip: t.projects.useSystemJdk,
                  onPressed: locked ? null : () => jdk(target, reset: true),
                  icon: const GlyphIcon(Glyphs.close, size: 16),
                ),
            ],
          ),
        ),
      ],
    );
  }

  Widget refresh(GradleSession target) => TextButton(
    key: ValueKey(('refresh', locked)),
    onPressed: locked ? null : () => run(target, ''),
    child: Text(t.common.refresh),
  );

  Widget tasks(GradleSession target) {
    final visible = target.visible;
    return Column(
      spacing: 4,
      children: [
        Row(
          children: [
            Expanded(
              child: SearchField(
                controller: target.search,
                height: 40,
                hintText: t.projects.filterTasks,
                autocorrect: false,
                fill: context.colorScheme.surfaceContainerHigh,
                onChanged: (text) => setState(() => target.filter(text)),
              ),
            ),
            refresh(target),
          ],
        ),
        Expanded(
          child: visible.isEmpty
              ? EmptyState(t.projects.noMatchingTasks, icon: Glyphs.search)
              : ListView.builder(
                  key: ValueKey(target._query),
                  itemCount: visible.length,
                  itemBuilder: (context, index) {
                    final task = visible[index];
                    return Row(
                      children: [
                        Expanded(
                          child: TooltipLabel(
                            task,
                            maxLines: 1,
                            style: AppTextStyle.subheadline.of(
                              context,
                              emphasized: task == target.job?.task,
                            ),
                          ),
                        ),
                        if (target.recent.contains(task))
                          Tooltip(
                            message: t.projects.recentlyRun,
                            child: GlyphIcon(
                              const Glyph([
                                GlyphCircle(12, 12, 9),
                                GlyphPath('M12 6 V12 L16 14'),
                              ]),
                              size: 14,
                              color: context.colorScheme.onSurfaceVariant,
                            ),
                          ),
                        IconButton(
                          key: ValueKey((task, locked)),
                          tooltip: t.projects.runTask(task: task),
                          onPressed: locked ? null : () => run(target, task),
                          icon: const GlyphIcon(
                            Glyph([
                              GlyphPath('M6 3 L21 12 L6 21 Z', solid: true),
                            ]),
                            size: 16,
                          ),
                        ),
                      ],
                    );
                  },
                ),
        ),
      ],
    );
  }

  Widget console(GradleRun job) {
    final log = job.log;
    final colors = context.colorScheme;
    final pivot = log.origin ?? 0;
    const center = ValueKey('gradle-origin');
    Widget row(int index) {
      final error = index == log.culprit;
      return Container(
        color: error ? colors.errorContainer : null,
        padding: const EdgeInsets.only(left: 8, right: 14),
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          spacing: 10,
          children: [
            SelectionContainer.disabled(
              child: Text(
                log.number(index),
                style: TextStyle(
                  color: error
                      ? colors.onErrorContainer
                      : colors.onSurfaceVariant,
                ),
              ),
            ),
            Expanded(
              child: Text(
                log.lines[index],
                style: error ? TextStyle(color: colors.onErrorContainer) : null,
              ),
            ),
          ],
        ),
      );
    }

    // Re-anchor at the actual line, not an estimated offset for wrapped text.
    return Card(
      inert: true,
      radius: 12,
      padding: const EdgeInsets.symmetric(vertical: 10),
      child: SelectionArea(
        key: ValueKey((job, log.origin)),
        child: DefaultTextStyle(
          style: TextStyle(
            color: colors.onSurface,
            fontFamily: 'monospace',
            fontSize: 12,
            height: 1.5,
          ),
          child: CustomScrollView(
            controller: scroll,
            physics: FollowEndScrollPhysics(
              isFollowing: () => log.origin == null,
            ),
            center: center,
            anchor: pivot == 0 ? 0 : clampDouble(pivot / job.lineCount, 0, .4),
            slivers: [
              if (pivot > 0)
                SliverList.builder(
                  itemCount: pivot,
                  itemBuilder: (_, i) => row(pivot - i - 1),
                ),
              SliverList.builder(
                key: center,
                itemCount: job.lineCount - pivot,
                itemBuilder: (_, i) => row(pivot + i),
              ),
            ],
          ),
        ),
      ),
    );
  }

  Widget output(GradleSession target, GradleRun job) {
    final log = job.log;
    final message = job.error ?? log.advice;
    final failed = job.finished && !job.success && !job.cancelled;
    final label = job.label(target.tasks.length);
    if (job.success &&
        target.tasks.isEmpty &&
        job.lineCount == 0 &&
        message.isEmpty) {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.end,
        children: [
          refresh(target),
          Expanded(child: EmptyState(label, icon: _terminal)),
        ],
      );
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: 6,
      children: [
        Row(
          children: [
            if (busy)
              Padding(
                padding: const EdgeInsets.only(right: 8),
                child: TickerMode(
                  enabled:
                      !context.disableAnimations && !Motion.fadesOnly(context),
                  child: const AppActivity(size: 16),
                ),
              ),
            Expanded(
              child: Semantics(
                liveRegion: true,
                child: TooltipLabel(
                  label,
                  maxLines: 1,
                  style: AppTextStyle.subheadline
                      .of(context, emphasized: true)
                      .copyWith(
                        color: failed
                            ? context.colorScheme.error
                            : context.colorScheme.onSurface,
                      ),
                ),
              ),
            ),
            if (log.culprit case final line?)
              TextButton(
                onPressed: () {
                  if (log.origin == line) {
                    scroll.jumpTo(0);
                  } else {
                    setState(() => log.origin = line);
                  }
                },
                child: Text(t.common.goToLine(line: line + 1)),
              ),
            if (busy)
              TextButton(
                key: ValueKey(('stop', job.stopping)),
                onPressed: job.stopping ? null : () => target._requestStop(job),
                child: Text(
                  job.stopping ? t.projects.stopping : t.projects.stop,
                ),
              )
            else if (!job.success)
              TextButton(
                key: ValueKey(('retry', locked)),
                onPressed: locked ? null : () => run(target, job.task),
                child: Text(t.common.retry),
              )
            else if (target.tasks.isEmpty)
              refresh(target),
          ],
        ),
        if (message.isNotEmpty)
          ConstrainedBox(
            constraints: BoxConstraints(
              maxHeight: job.lineCount == 0 ? 110 : 48,
            ),
            child: SingleChildScrollView(
              child: Semantics(
                liveRegion: true,
                child: Text(message, style: context.listSubtitleStyle),
              ),
            ),
          ),
        if (busy || job.lineCount > 0) Expanded(child: console(job)),
      ],
    );
  }

  Widget body(GradleSession target, GradleRun job, double width) {
    final panel = output(target, job);
    if (target.tasks.isEmpty) return panel;
    final narrow = width < 600;
    final sidebar = narrow ? 4 : clampDouble(width * .35, 250, 320).round();
    return Flex(
      direction: narrow ? Axis.vertical : Axis.horizontal,
      spacing: narrow ? 8 : 20,
      children: [
        Expanded(flex: sidebar, child: tasks(target)),
        Expanded(flex: narrow ? 6 : width.round() - sidebar, child: panel),
      ],
    );
  }

  Widget picker(Future<List<RecentProject>> future) => Center(
    child: SizedBox(
      width: 520,
      child: FutureBuilder(
        future: future,
        builder: (context, snapshot) {
          if (choosing || snapshot.connectionState != ConnectionState.done) {
            return TickerMode(
              enabled: !context.disableAnimations && !Motion.fadesOnly(context),
              child: AppActivity(
                size: 22,
                semanticLabel: t.projects.loadingProjects,
              ),
            );
          }
          final projects = snapshot.data ?? const <RecentProject>[];
          return SingleChildScrollView(
            padding: const EdgeInsets.all(20),
            child: Column(
              spacing: 4,
              children: [
                FilledButton(
                  onPressed: () => open(projects),
                  child: Text(t.projects.chooseGradleProject),
                ),
                for (final project in projects)
                  Row(
                    key: ValueKey(project.root),
                    children: [
                      Expanded(
                        child: TextButton(
                          onPressed: () => open(projects, project.root),
                          child: Align(
                            alignment: AlignmentDirectional.centerStart,
                            child: TooltipLabel(project.root, maxLines: 1),
                          ),
                        ),
                      ),
                      IconButton(
                        tooltip: t.projects.forgetProject(root: project.root),
                        onPressed: () => forget(project.root),
                        icon: const GlyphIcon(Glyphs.close, size: 16),
                      ),
                    ],
                  ),
                if (snapshot.error case final error?) ...[
                  Text(_message(error)),
                  TextButton(onPressed: browse, child: Text(t.common.retry)),
                ],
                if (session != null)
                  TextButton(
                    onPressed: () => setState(() => history = null),
                    child: Text(t.common.cancel),
                  ),
              ],
            ),
          );
        },
      ),
    ),
  );

  @override
  Widget build(BuildContext context) {
    if (history case final future?) return picker(future);
    final target = session!;
    return Padding(
      padding: const EdgeInsets.fromLTRB(20, 8, 20, 16),
      child: ListenableBuilder(
        listenable: target,
        builder: (context, _) => LayoutBuilder(
          builder: (context, size) {
            final job = target.job;
            final width = job == null
                ? clampDouble(size.maxWidth, 0, 520)
                : size.maxWidth;
            return Column(
              mainAxisAlignment: MainAxisAlignment.center,
              spacing: job == null ? 20 : 12,
              children: [
                SizedBox(width: width, child: header(target, width)),
                if (job == null)
                  FilledButton(
                    key: ValueKey(locked),
                    onPressed: locked ? null : () => run(target, ''),
                    child: Text(t.projects.discoverTasks),
                  )
                else
                  Expanded(child: body(target, job, width)),
              ],
            );
          },
        ),
      ),
    );
  }
}
