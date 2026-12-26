part of 'main.dart';

class _PreferencesPanel extends StatefulWidget {
  const _PreferencesPanel({
    required this.config,
    required this.guard,
    required this.locked,
  });
  final AppSettings config;
  final _Guard guard;
  final bool locked;
  @override
  State<_PreferencesPanel> createState() => _PreferencesPanelState();
}

class _PreferencesPanelState extends State<_PreferencesPanel> {
  double? editing;
  bool saving = false;

  Future<void> save({
    String? language,
    String? appearance,
    int? memory,
    String? java21,
    String? java25,
    String? games,
  }) async {
    if (saving) return;
    setState(() => saving = true);
    final config = widget.config;
    final next = AppSettings(
      language: language ?? config.language,
      appearance: appearance ?? config.appearance,
      memoryMb: memory ?? config.memoryMb,
      java21: java21 ?? config.java21,
      java25: java25 ?? config.java25,
      games: games ?? config.games,
    );
    try {
      await widget.guard(() async {
        await settingsSave(preview: _preview, value: next);
        _preferences.value = next;
      });
    } finally {
      if (mounted) {
        setState(() {
          saving = false;
          editing = null;
        });
      }
    }
  }

  Future<void> move(String destination) async {
    if (destination == widget.config.games) return;
    final label = destination.isEmpty
        ? tr('the default folder', '默认目录')
        : destination;
    final ok = await showFloatingDialog<bool>(
      context: context,
      child: AlertDialog(
        title: tr('Move all game files?', '移动所有游戏文件？'),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: Text(tr('Cancel', '取消')),
          ),
          TextButton(
            onPressed: () => Navigator.pop(context, true),
            child: Text(tr('Move', '移动')),
          ),
        ],
        child: Text(
          tr(
            'Close all games first. Worlds, mods and settings will move to $label. Choose the same disk.',
            '请先关闭所有游戏。存档、模组和配置将移动到$label。请选择同一磁盘。',
          ),
        ),
      ),
    );
    if (ok == true && mounted) await save(games: destination);
  }

  Widget location(String title, String value, {int? java}) {
    final locked = java == null && widget.locked;
    Future<void> change(String path) async {
      if (java == null) {
        await move(path);
        return;
      }
      await save(
        java21: java == 21 ? path : null,
        java25: java == 25 ? path : null,
      );
    }

    return ListRow(
      title: Text(title),
      subtitle: Text(
        value.isEmpty
            ? (java == null ? tr('Default', '默认目录') : tr('Automatic', '自动'))
            : value,
        maxLines: 2,
        overflow: TextOverflow.ellipsis,
      ),
      trailing: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          if (value.isNotEmpty)
            TextButton(
              key: ValueKey(('reset', locked)),
              onPressed: locked ? null : () => change(''),
              child: Text(tr('Reset', '重置')),
            ),
          TextButton(
            key: ValueKey(('choose', locked)),
            onPressed: locked
                ? null
                : () => widget.guard(() async {
                    final path = await getDirectoryPath(
                      confirmButtonText: tr('Choose', '选择'),
                    );
                    if (!mounted || path == null) return;
                    final folder = _preview
                        ? 'Dimensions Preview Games'
                        : 'Dimensions Games';
                    await change(
                      java == null
                          ? '$path${Platform.pathSeparator}$folder'
                          : path,
                    );
                  }),
            child: Text(tr('Choose…', '选择…')),
          ),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final config = widget.config;
    final memory = editing ?? config.memoryMb.toDouble();
    final system = tr('System', '跟随系统');
    return AbsorbPointer(
      absorbing: saving,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: 10,
        children: [
          Text(
            tr('Language', '语言'),
            style: const TextStyle(fontSize: 18, fontWeight: FontWeight.w600),
          ),
          SegmentedControl<String>(
            value: config.language,
            segments: [('system', system), ('zh', '简体中文'), ('en', 'English')],
            onChanged: (value) => save(language: value),
          ),
          Text(
            tr('Appearance', '外观'),
            style: const TextStyle(fontSize: 18, fontWeight: FontWeight.w600),
          ),
          SegmentedControl<String>(
            value: config.appearance,
            segments: [
              ('system', system),
              ('light', tr('Light', '浅色')),
              ('dark', tr('Dark', '深色')),
            ],
            onChanged: (value) => save(appearance: value),
          ),
          Text(
            tr(
              'New instance memory · ${memory.round()} MB',
              '新实例内存 · ${memory.round()} MB',
            ),
          ),
          Slider(
            min: 1024,
            max: 32768,
            divisions: 62,
            value: memory,
            onChanged: (value) => setState(() => editing = value),
            onChangeEnd: (value) => save(memory: value.round()),
          ),
          location('Java 21', config.java21, java: 21),
          location('Java 25', config.java25, java: 25),
          location(tr('Game files', '游戏目录'), config.games),
        ],
      ),
    );
  }
}
