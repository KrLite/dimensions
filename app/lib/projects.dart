part of 'main.dart';

class _GradleRun {
  _GradleRun(this.task);

  final String task;
  String? id;
  bool stopping = false;
  bool finished = false;
  bool success = false;
  bool cancelled = false;
  String? error;
  _LogTail log = _LogTail(
    const SessionReport(text: '', culprit: -1, advice: '', issues: []),
    live: true,
  );

  // Gradle terminates each output line, including the last one, with a newline.
  int get lineCount =>
      log.lines.length - (log.report.text.endsWith('\n') ? 1 : 0);

  String label(int count) {
    if (task.isEmpty) {
      if (!finished) return tr('Discovering tasks…', '正在查找任务…');
      if (cancelled) return tr('Discovery stopped', '已停止查找');
      if (!success) return tr('Discovery failed', '查找失败');
      if (count == 0) return tr('No tasks found', '未找到任务');
      return tr(count == 1 ? '1 task' : '$count tasks', '$count 个任务');
    }
    if (!finished) return tr('Running · $task', '运行中 · $task');
    if (cancelled) return tr('Stopped · $task', '已停止 · $task');
    return success
        ? tr('Succeeded · $task', '成功 · $task')
        : tr('Failed · $task', '失败 · $task');
  }
}

// A grant belongs to one inspection, never to a path in a history of projects.
class _GradleSession extends ChangeNotifier {
  _GradleSession(this.project) : root = Directory(project.root).absolute.path;

  final GradleProject project;
  final String root;
  String javaHome = '';
  bool trusted = false;
  _GradleRun? job;
  Timer? _timer;
  Completer<void>? _waiting;
  bool _disposed = false;

  List<String> tasks = const [];
  List<String> visible = const [];
  String _query = '';

  bool get busy => job?.finished == false;
  bool canRun(String task) =>
      trusted && !busy && (task.isEmpty || tasks.contains(task));

  void filter(String text) {
    _query = text.trim().toLowerCase();
    visible = _query.isEmpty
        ? tasks
        : tasks
              .where((t) => t.toLowerCase().contains(_query))
              .toList(growable: false);
  }

  Future<void> run(String task) async {
    if (!canRun(task)) return;
    final current = job = _GradleRun(task);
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
  }

  bool get _watching => !_disposed || _waiting != null;

  void _schedule(_GradleRun current) {
    _timer = Timer(const Duration(milliseconds: 500), () => _poll(current));
  }

  Future<void> _poll(_GradleRun current) async {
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
    _accept(current, status);
    if (!status.finished) _schedule(current);
  }

  void _accept(_GradleRun current, GradleStatus status) {
    final log = current.log.advance(
      SessionReport(
        text: status.output,
        culprit: status.culprit,
        advice: status.advice,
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
      if (current.task.isEmpty && current.success) {
        tasks = status.tasks;
        filter(tasks.isEmpty ? '' : _query);
      }
      _finish(current);
    } else if (changed && !_disposed) {
      notifyListeners();
    }
  }

  void _finish(_GradleRun current) {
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

  void _requestStop(_GradleRun current) {
    if (current.stopping) return;
    current.stopping = true;
    current.error = null;
    if (current.id != null) unawaited(_cancel(current));
    if (!_disposed) notifyListeners();
  }

  Future<void> _cancel(_GradleRun current) async {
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
    super.dispose();
  }
}

bool _testProjects() {
  _GradleSession open(String path) => _GradleSession(
    GradleProject(
      root: path,
      name: 'demo',
      environments: const [],
      wrapper: 'wrapper-$path',
    ),
  );
  GradleStatus result({
    List<String> tasks = const [],
    bool finished = true,
    bool cancelled = false,
    String output = '',
    int culprit = -1,
  }) => GradleStatus(
    finished: finished,
    success: finished && culprit == -1,
    cancelled: cancelled,
    output: output,
    tasks: tasks,
    culprit: culprit,
    advice: '',
  );

  final session = open('one');
  assert(!session.canRun(''));
  session.trusted = true;
  assert(session.canRun('') && !session.canRun('build'));
  final discovery = session.job = _GradleRun('');
  final tasks = ['build', ':client:runClient', ':server:runServer'];
  session._accept(discovery, result(tasks: tasks));
  session.filter(' RUNc ');
  assert(listEquals(session.visible, [':client:runClient']));
  assert(session.canRun('build') && !session.canRun('runClient'));
  final build = session.job = _GradleRun('build');
  session._accept(build, result(finished: false, output: 'start'));
  assert(
    session.busy &&
        !session.canRun('') &&
        build.lineCount == 1 &&
        build.log.culprit == null,
  );
  session._accept(build, result(output: 'start\n\nfailure\n', culprit: 2));
  assert(
    build.lineCount == 3 &&
        build.log.culprit == 2 &&
        build.log.number(2) == '3',
  );
  assert(!build.success && session.canRun(build.task));
  final refresh = session.job = _GradleRun('');
  final stopped = session.stop();
  assert(
    refresh.stopping && session.busy && identical(stopped, session.stop()),
  );
  session._accept(refresh, result(cancelled: true));
  assert(!session.busy && !refresh.success && session.canRun('build'));
  final retry = session.job = _GradleRun('');
  session._accept(retry, result(tasks: ['new:runClient', 'check']));
  assert(
    listEquals(session.visible, ['new:runClient']) && !session.canRun('build'),
  );
  session.dispose();
  final switched = open('two');
  assert(
    !switched.canRun('') && switched.visible.isEmpty && switched.job == null,
  );
  switched.dispose();
  return true;
}

class _Projects extends StatefulWidget {
  const _Projects({super.key});

  @override
  State<_Projects> createState() => _ProjectsState();
}

class _ProjectsState extends State<_Projects> {
  _GradleSession? session;
  bool choosing = false;
  final scroll = ScrollController(keepScrollOffset: false);

  bool get busy => session?.busy ?? false;
  bool get locked => choosing || busy;
  Future<void> stop() => session?.stop() ?? Future.value();

  @override
  void initState() {
    super.initState();
    assert(_testProjects());
  }

  @override
  void dispose() {
    session?.dispose();
    scroll.dispose();
    super.dispose();
  }

  Future<void> choose({bool jdk = false}) async {
    if (locked) return;
    setState(() => choosing = true);
    try {
      final path = await getDirectoryPath(
        confirmButtonText: jdk
            ? tr('Choose JDK', '选择 JDK')
            : tr('Open Gradle Project', '打开 Gradle 项目'),
        canCreateDirectories: false,
      );
      if (path == null || !mounted) return;
      if (jdk) {
        session!.javaHome = path;
      } else {
        final project = await inspectProject(path: path);
        if (!mounted) return;
        session?.dispose();
        session = _GradleSession(project);
      }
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
    } finally {
      if (mounted) setState(() => choosing = false);
    }
  }

  Future<void> run(_GradleSession target, String task) async {
    if (locked || target != session) return;
    if (!target.trusted) {
      setState(() => choosing = true);
      final trust = await showFloatingDialog<bool>(
        context: context,
        child: AlertDialog(
          title: tr('Trust this project?', '信任此项目？'),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: Text(tr('Cancel', '取消')),
            ),
            TextButton(
              onPressed: () => Navigator.pop(context, true),
              child: Text(tr('Trust & Discover', '信任并查找任务')),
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
              Text(
                tr(
                  'The Gradle wrapper and build scripts execute code on your computer, even when listing tasks.',
                  '即使只是列出任务，Gradle 包装器和构建脚本也会在你的电脑上执行代码。',
                ),
              ),
            ],
          ),
        ),
      );
      if (!mounted || session != target) return;
      setState(() => choosing = false);
      if (trust != true) return;
      target.trusted = true;
    }
    await target.run(task);
  }

  Widget header(_GradleSession target, double width) {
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
                [...info.environments, target.root].join(' · '),
                maxLines: 1,
                style: context.listCaptionStyle,
              ),
            ],
          ),
        ),
        TextButton(
          key: ValueKey(('project', locked)),
          onPressed: locked ? null : choose,
          child: Text(tr('Change…', '切换…')),
        ),
        ConstrainedBox(
          constraints: BoxConstraints(maxWidth: width * .4),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Flexible(
                child: TextButton(
                  key: ValueKey(('jdk', locked)),
                  onPressed: locked ? null : () => choose(jdk: true),
                  child: TooltipLabel(
                    home.isEmpty ? tr('System JDK…', '系统 JDK…') : 'JDK · $home',
                    maxLines: 1,
                  ),
                ),
              ),
              if (home.isNotEmpty)
                IconButton(
                  key: ValueKey(locked),
                  tooltip: tr('Use system JDK', '使用系统 JDK'),
                  onPressed: locked
                      ? null
                      : () => setState(() => target.javaHome = ''),
                  icon: const GlyphIcon(Glyphs.close, size: 16),
                ),
            ],
          ),
        ),
      ],
    );
  }

  Widget refresh(_GradleSession target) => TextButton(
    key: ValueKey(('refresh', locked)),
    onPressed: locked ? null : () => run(target, ''),
    child: Text(tr('Refresh', '刷新')),
  );

  Widget tasks(_GradleSession target) {
    final visible = target.visible;
    return Column(
      spacing: 4,
      children: [
        Row(
          children: [
            Expanded(
              child: SearchField(
                height: 40,
                hintText: tr('Filter tasks', '筛选任务'),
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
              ? Center(child: Text(tr('No matches', '没有匹配的任务')))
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
                        IconButton(
                          key: ValueKey((task, locked)),
                          tooltip: tr('Run $task', '运行 $task'),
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

  Widget console(_GradleRun job) {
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

  Widget output(_GradleSession target, _GradleRun job) {
    final log = job.log;
    final message = job.error ?? log.advice;
    final failed = job.finished && !job.success && !job.cancelled;
    final label = job.label(target.tasks.length);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: 6,
      children: [
        Row(
          children: [
            if (busy)
              const Padding(
                padding: EdgeInsets.only(right: 8),
                child: ActivityIndicator(size: 16),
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
                child: Text(
                  tr('Jump to error · ${line + 1}', '跳至错误 · 第 ${line + 1} 行'),
                ),
              ),
            if (busy)
              TextButton(
                key: ValueKey(('stop', job.stopping)),
                onPressed: job.stopping ? null : () => target._requestStop(job),
                child: Text(
                  job.stopping ? tr('Stopping…', '正在停止…') : tr('Stop', '停止'),
                ),
              )
            else if (!job.success)
              TextButton(
                key: ValueKey(('retry', locked)),
                onPressed: locked ? null : () => run(target, job.task),
                child: Text(tr('Retry', '重试')),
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

  Widget body(_GradleSession target, _GradleRun job, double width) {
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

  @override
  Widget build(BuildContext context) {
    final target = session;
    if (target == null) {
      return Center(
        child: choosing
            ? ActivityIndicator(
                size: 22,
                semanticLabel: tr('Opening project', '正在打开项目'),
              )
            : FilledButton(
                onPressed: choose,
                child: Text(tr('Open Gradle Project…', '打开 Gradle 项目…')),
              ),
      );
    }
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
                    child: Text(tr('Discover Tasks…', '查找任务…')),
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
