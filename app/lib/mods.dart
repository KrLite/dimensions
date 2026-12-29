import 'package:file_selector/file_selector.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge.dart'
    show AnyhowException;
import 'package:prism_ui/prism_ui.dart';

import 'dependency_graph.dart';
import 'download_manager.dart';
import 'src/rust/api.dart';
import 'strings.dart';

class ModsPanel extends StatefulWidget {
  const ModsPanel({
    super.key,
    required this.instance,
    required this.submit,
    required this.preview,
    required this.locked,
    this.visible = true,
    this.issue,
  });

  final Instance instance;
  final void Function(ModInstall, Rect) submit;
  final bool preview;
  final bool locked;
  final bool visible;
  final DependencyIssue? issue;

  @override
  State<ModsPanel> createState() => _ModsPanelState();
}

class _ModRequirement extends StatelessWidget {
  const _ModRequirement({required this.issue, required this.onFix});
  final ModIssue issue;
  final VoidCallback? onFix;

  @override
  Widget build(BuildContext context) {
    final current = issue.installed;
    final required = issue.constraint == '*'
        ? issue.id
        : '${issue.id} ${issue.constraint}';
    final description = current == null
        ? t.mods.missingRequirement(requirement: required)
        : t.mods.incompatibleVersion(requirement: required, current: current);
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 3),
      child: Row(
        spacing: 8,
        children: [
          Expanded(
            child: Tooltip(
              message: description,
              child: Text(
                description,
                maxLines: 2,
                overflow: TextOverflow.ellipsis,
                style: context.listSubtitleStyle.copyWith(
                  color: context.colorScheme.error,
                ),
              ),
            ),
          ),
          if (current == null)
            Tooltip(
              message: issue.disabled ?? t.mods.searchModrinth,
              child: TextButton(
                key: ValueKey(onFix == null),
                onPressed: onFix,
                child: Text(
                  issue.disabled == null ? t.mods.find : t.mods.enable,
                ),
              ),
            ),
        ],
      ),
    );
  }
}

typedef _Review = ({Project project, ModPlan plan});

class _ModsPanelState extends State<ModsPanel> {
  final _filter = TextEditingController();
  final _query = TextEditingController();
  Future<List<GameMod>>? _mods;
  Future<bool>? _undo;
  bool _browsing = false;
  List<Project>? _projects;
  _Review? _review;
  int _request = 0;
  String? _activity;
  String? _error;

  String get _id => widget.instance.id;
  bool get _busy => _activity != null;
  bool get _canChange => !_busy && !widget.locked;

  @override
  void initState() {
    super.initState();
    if (widget.issue case final issue?) {
      _browsing = true;
      _query.text = issue.modId;
      _search();
    }
  }

  @override
  void didUpdateWidget(ModsPanel oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.instance.id != _id || oldWidget.preview != widget.preview) {
      _resetSearch();
      _showInstalled();
    } else if (widget.visible && !oldWidget.visible) {
      _mods = null;
      _undo = null;
    }
  }

  @override
  void dispose() {
    _filter.dispose();
    _query.dispose();
    super.dispose();
  }

  void _resetSearch() {
    _request++;
    _activity = null;
    _error = null;
    _projects = null;
    _review = null;
  }

  String _message(Object error) => switch (error) {
    AnyhowException e => e.message,
    String message => message,
    _ => t.mods.operationFailed,
  };

  Future<void> _run<T>(
    String activity,
    Future<T> Function() task,
    ValueChanged<T> apply,
  ) async {
    if (_busy) return;
    final request = ++_request;
    setState(() {
      _activity = activity;
      _error = null;
    });
    late T result;
    try {
      result = await task();
    } catch (error) {
      if (mounted && request == _request) {
        setState(() {
          _activity = null;
          _error = _message(error);
        });
      }
      return;
    }
    if (!mounted || request != _request) return;
    setState(() {
      _activity = null;
      apply(result);
    });
  }

  void _toggle(GameMod mod) {
    if (!_canChange) return;
    _run<void>(
      '${t.mods.updating} ${mod.name}',
      () => toggleMod(id: _id, preview: widget.preview, filename: mod.filename),
      (_) => _mods = null,
    );
  }

  void _fix(ModIssue issue) {
    if (!_canChange) return;
    final file = issue.disabled;
    if (file == null) {
      _query.text = issue.id;
      setState(() {
        _resetSearch();
        _browsing = true;
      });
      _search();
      return;
    }
    _run<void>(
      t.mods.enablingMod(mod: issue.id),
      () => enableDependency(
        id: _id,
        preview: widget.preview,
        dependency: issue.id,
        filename: file,
      ),
      (_) => _mods = null,
    );
  }

  void _import() {
    if (!_canChange) return;
    _run<bool>(
      t.mods.importingJar,
      () async {
        final request = _request;
        final file = await openFile(
          acceptedTypeGroups: const [
            XTypeGroup(label: 'JAR', extensions: ['jar']),
          ],
        );
        if (file == null || !mounted || request != _request || widget.locked) {
          return false;
        }
        await importMod(id: _id, preview: widget.preview, path: file.path);
        return true;
      },
      (imported) {
        if (imported) _showInstalled();
      },
    );
  }

  void _showInstalled() {
    _browsing = false;
    _review = null;
    _projects = null;
    _query.clear();
    _filter.clear();
    _mods = null;
    _undo = null;
  }

  void _search() {
    final query = _query.text.trim();
    if (query.isEmpty) return;
    _run<List<Project>>(
      t.mods.searchingModrinth,
      () => searchMods(id: _id, preview: widget.preview, query: query),
      (projects) => _projects = projects,
    );
  }

  void _plan(Project project) {
    _run<ModPlan>(
      t.mods.checkingFiles,
      () => planMod(
        id: _id,
        preview: widget.preview,
        project: project.id,
        repair: widget.issue?.repair,
      ),
      (plan) => _review = (project: project, plan: plan),
    );
  }

  void _install(_Review review, BuildContext button) {
    if (!_canChange) return;
    final box = button.findRenderObject()! as RenderBox;
    widget.submit(
      ModInstall(
        target: _id,
        name: review.project.title,
        project: review.project.id,
        digest: review.plan.digest,
        repair: widget.issue?.repair,
      ),
      box.localToGlobal(Offset.zero) & box.size,
    );
    if (widget.issue != null) {
      Navigator.pop(context);
    } else {
      setState(_showInstalled);
    }
  }

  Future<void> _restore() async {
    final id = _id;
    final ok = await showFloatingDialog<bool>(
      context: context,
      child: AlertDialog(
        title: t.mods.confirmUndoReplacement,
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: Text(t.common.cancel),
          ),
          TextButton(
            onPressed: () => Navigator.pop(context, true),
            child: Text(t.common.restore),
          ),
        ],
        child: Text(t.mods.undoReplacementDescription),
      ),
    );
    if (ok != true || !mounted || id != _id || !_canChange) return;
    _run<void>(
      t.mods.restoringMod,
      () => undoMod(id: id, preview: widget.preview),
      (_) => _showInstalled(),
    );
  }

  Widget _notice(String message) =>
      Center(child: Text(message, style: context.listSubtitleStyle));

  Widget _problem(String message, String action, VoidCallback onPressed) => Row(
    children: [
      Expanded(
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxHeight: 80),
          child: SingleChildScrollView(
            child: Semantics(
              liveRegion: true,
              child: Text(
                message,
                style: context.listSubtitleStyle.copyWith(
                  color: context.colorScheme.error,
                ),
              ),
            ),
          ),
        ),
      ),
      TextButton(onPressed: onPressed, child: Text(action)),
    ],
  );

  Widget _installed(
    BuildContext context,
    AsyncSnapshot<List<GameMod>> snapshot,
  ) {
    final ready = snapshot.connectionState == ConnectionState.done;
    if (ready && snapshot.hasError) {
      return _problem(
        _message(snapshot.error!),
        t.common.retry,
        () => setState(() => _mods = null),
      );
    }
    final mods = snapshot.data;
    if (mods == null) {
      return Center(
        child: ActivityIndicator(size: 24, semanticLabel: t.mods.loadingMods),
      );
    }
    if (mods.isEmpty) return _notice(t.mods.noModsInstalled);
    final filter = _filter.text.trim().toLowerCase();
    final matches = filter.isEmpty
        ? mods
        : mods
              .where(
                (mod) =>
                    mod.name.toLowerCase().contains(filter) ||
                    mod.filename.toLowerCase().contains(filter) ||
                    mod.version.toLowerCase().contains(filter) ||
                    mod.issues.any((issue) => issue.id.contains(filter)),
              )
              .toList(growable: false);
    if (matches.isEmpty) return _notice(t.mods.noMatchingMods);
    return ListView.builder(
      itemCount: matches.length,
      itemBuilder: (context, index) {
        final mod = matches[index];
        final title = mod.name.isEmpty ? mod.filename : mod.name;
        final row = ListRow(
          key: ValueKey(mod.filename),
          title: Tooltip(
            message: mod.filename,
            child: Text(title, maxLines: 1, overflow: TextOverflow.ellipsis),
          ),
          subtitle: mod.version.isEmpty
              ? Text(
                  t.mods.invalidOrIncompatibleJar,
                  style: TextStyle(color: context.colorScheme.error),
                )
              : Text(mod.version, maxLines: 1, overflow: TextOverflow.ellipsis),
          trailing: Switch(
            semanticLabel: title,
            value: mod.enabled,
            onChanged:
                ready && _canChange && (mod.enabled || mod.version.isNotEmpty)
                ? (_) => _toggle(mod)
                : null,
          ),
        );
        if (mod.issues.isEmpty) return row;
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            row,
            for (final issue in mod.issues)
              _ModRequirement(
                issue: issue,
                onFix: ready && _canChange ? () => _fix(issue) : null,
              ),
          ],
        );
      },
    );
  }

  Widget _results() {
    final projects = _projects;
    if (projects == null) return const SizedBox.shrink();
    if (projects.isEmpty) return _notice(t.mods.noMatchingMods);
    return ListView.builder(
      itemCount: projects.length,
      itemBuilder: (context, index) {
        final project = projects[index];
        return ListRow(
          title: Text(
            project.title,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
          ),
          subtitle: Text(
            project.description,
            maxLines: 2,
            overflow: TextOverflow.ellipsis,
          ),
          trailing: TextButton(
            key: ValueKey(_busy),
            onPressed: _busy ? null : () => _plan(project),
            child: Text(t.mods.review),
          ),
        );
      },
    );
  }

  Widget _toolbar() => Row(
    key: ValueKey(_browsing),
    spacing: 8,
    children: [
      if (_browsing && widget.issue == null)
        TextButton(
          onPressed: () => setState(() {
            _resetSearch();
            _browsing = false;
          }),
          child: Text(t.common.back),
        ),
      Expanded(
        child: SearchField(
          controller: _browsing ? _query : _filter,
          hintText: _browsing ? t.mods.searchModrinth : t.mods.filterMods,
          autofocus: _browsing,
          autocorrect: false,
          fill: context.colorScheme.surfaceContainerHigh,
          onChanged: (_) => setState(() {
            if (_browsing) _resetSearch();
          }),
          onSubmitted: _browsing ? _search : null,
        ),
      ),
      if (_browsing)
        FilledButton(
          // Prism 0.2 synchronously dirties the old button when enabled changes.
          key: ValueKey(_busy || _query.text.trim().isEmpty),
          onPressed: _busy || _query.text.trim().isEmpty ? null : _search,
          child: Text(t.common.search),
        )
      else ...[
        TextButton(
          key: ValueKey(('import', _canChange)),
          onPressed: _canChange ? _import : null,
          child: Text(t.mods.importJar),
        ),
        FilledButton(
          key: ValueKey(('browse', _busy)),
          onPressed: _busy
              ? null
              : () => setState(() {
                  _error = null;
                  _browsing = true;
                }),
          child: const Text('Modrinth'),
        ),
      ],
    ],
  );

  @override
  Widget build(BuildContext context) {
    if (!widget.visible && _mods == null && !_browsing) {
      return const SizedBox.shrink();
    }
    final issue = widget.issue;
    final review = _review;
    final installing = review != null && _busy;
    void cancel() {
      if (installing) return;
      if (review == null) {
        Navigator.of(context).pop(false);
        return;
      }
      setState(() {
        _review = null;
        _error = null;
      });
    }

    final panel = Column(
      mainAxisSize: issue == null ? MainAxisSize.max : MainAxisSize.min,
      spacing: 8,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (issue != null)
          Row(
            children: [
              Expanded(
                child: Text(
                  '${issue.parent} → ${issue.modId} ${issue.constraint}',
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                ),
              ),
              if (review == null)
                TextButton(onPressed: cancel, child: Text(t.common.close)),
            ],
          ),
        if (review == null)
          _toolbar()
        else
          Text(
            review.plan.replacing == null
                ? t.mods.confirmInstall(project: review.project.title)
                : t.mods.confirmReplace(project: review.project.title),
            style: AppTextStyle.headline.of(context),
            maxLines: 2,
            overflow: TextOverflow.ellipsis,
          ),
        if (_activity case final activity?)
          Center(child: ActivityIndicator(size: 20, semanticLabel: activity)),
        if (_error case final error?)
          _problem(error, t.mods.dismiss, () => setState(() => _error = null)),
        if (review != null) ...[
          if (review.plan.replacing case final old?)
            Text(
              '$old → ${review.plan.releases.first.filename}',
              style: context.listSubtitleStyle,
            ),
          Flexible(
            child: DependencyGraph(plan: review.plan, compact: issue != null),
          ),
          Row(
            key: ValueKey((_busy, widget.locked)),
            mainAxisAlignment: MainAxisAlignment.end,
            spacing: 8,
            children: [
              TextButton(
                onPressed: _busy ? null : cancel,
                child: Text(t.common.cancel),
              ),
              Builder(
                builder: (button) => FilledButton(
                  onPressed: _canChange && review.plan.files.isNotEmpty
                      ? () => _install(review, button)
                      : null,
                  child: Text(
                    review.plan.replacing == null
                        ? t.common.install
                        : t.mods.replace,
                  ),
                ),
              ),
            ],
          ),
        ] else if (_browsing)
          Expanded(child: _results())
        else
          Expanded(
            child: FutureBuilder<List<GameMod>>(
              key: ValueKey((_id, widget.preview)),
              future: _mods ??= listMods(id: _id, preview: widget.preview),
              builder: _installed,
            ),
          ),
        if (!_browsing && widget.issue == null)
          FutureBuilder<bool>(
            future: _undo ??= canUndoMod(id: _id, preview: widget.preview),
            builder: (_, snapshot) => snapshot.data == true
                ? Align(
                    alignment: Alignment.centerRight,
                    child: TextButton(
                      key: ValueKey(_canChange),
                      onPressed: _canChange ? _restore : null,
                      child: Text(t.mods.undoReplacement),
                    ),
                  )
                : const SizedBox.shrink(),
          ),
      ],
    );
    if (issue == null) return panel;
    return PopScope(
      canPop: !installing,
      child: CallbackShortcuts(
        bindings: {const SingleActivator(LogicalKeyboardKey.escape): cancel},
        child: Focus(autofocus: true, child: panel),
      ),
    );
  }
}
