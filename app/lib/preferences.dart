part of 'main.dart';

class _MemorySlider extends StatefulWidget {
  const _MemorySlider({
    required this.title,
    required this.value,
    required this.onChanged,
    this.onEnd,
  });
  final String title;
  final double value;
  final ValueChanged<double> onChanged;
  final ValueChanged<double>? onEnd;

  @override
  State<_MemorySlider> createState() => _MemorySliderState();
}

class _MemorySliderState extends State<_MemorySlider> {
  final label = OverlayPortalController();
  static const min = 1024.0, max = 32768.0;
  late final input = TextEditingController(
    text: widget.value.round().toString(),
  );
  final focus = FocusNode();

  @override
  void initState() {
    super.initState();
    focus.addListener(_edit);
  }

  void _edit() {
    if (focus.hasFocus) {
      input.selection = TextSelection(
        baseOffset: 0,
        extentOffset: input.text.length,
      );
      return;
    }
    final value = int.tryParse(input.text);
    if (value == null || value < min || value > max || value == widget.value) {
      input.text = widget.value.round().toString();
      return;
    }
    input.text = value.toString();
    widget.onChanged(value.toDouble());
    widget.onEnd?.call(value.toDouble());
  }

  @override
  void didUpdateWidget(_MemorySlider oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.value != widget.value) {
      input.text = widget.value.round().toString();
    }
  }

  @override
  void dispose() {
    focus.dispose();
    input.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final text = '${widget.value.round()} MB';
    return Column(
      children: [
        Row(
          children: [
            Expanded(child: Text(widget.title, style: context.listTitleStyle)),
            Tooltip(
              message: '1024–32768 MB',
              child: SizedBox(
                width: 78,
                child: Semantics(
                  label: '${widget.title} (MB)',
                  child: TextField(
                    controller: input,
                    focusNode: focus,
                    textAlign: TextAlign.end,
                    keyboardType: TextInputType.number,
                    inputFormatters: [FilteringTextInputFormatter.digitsOnly],
                    onTapOutside: (_) => focus.unfocus(),
                    onSubmitted: (_) => focus.unfocus(),
                    decoration: const InputDecoration(
                      contentPadding: EdgeInsets.symmetric(
                        horizontal: 9,
                        vertical: 5,
                      ),
                    ),
                  ),
                ),
              ),
            ),
            const SizedBox(width: 6),
            Text('MB', style: context.listSubtitleStyle),
          ],
        ),
        // Prism paints its inline label outside the track. Keep the group
        // clipped for row highlights and position the value in the overlay.
        OverlayPortal.overlayChildLayoutBuilder(
          controller: label,
          overlayChildBuilder: (context, info) {
            final t = (widget.value - min) / (max - min);
            final fraction = Directionality.of(context) == TextDirection.rtl
                ? 1 - t
                : t;
            final anchor = MatrixUtils.transformPoint(
              info.childPaintTransform,
              Offset(
                info.childSize.width * fraction,
                info.childSize.height / 2,
              ),
            );
            return IgnorePointer(
              child: CustomSingleChildLayout(
                delegate: _MemoryLabelPosition(
                  anchor,
                  info.childSize.height / 2 + 10,
                ),
                child: DecoratedBox(
                  decoration: ShapeDecoration(
                    shape: AppShape.md,
                    color: context.colorScheme.inverseSurface,
                  ),
                  child: Padding(
                    padding: const EdgeInsets.symmetric(
                      horizontal: 8,
                      vertical: 7,
                    ),
                    child: Text(
                      text,
                      style: AppTextStyle.subheadline
                          .of(context, emphasized: true)
                          .copyWith(
                            color: context.colorScheme.onInverseSurface,
                          ),
                    ),
                  ),
                ),
              ),
            );
          },
          child: Listener(
            onPointerDown: (_) => label.show(),
            onPointerUp: (_) => label.hide(),
            onPointerCancel: (_) => label.hide(),
            child: Semantics(
              label: widget.title,
              child: Slider(
                min: min,
                max: max,
                divisions: 31,
                value: widget.value,
                onChanged: widget.onChanged,
                onChangeEnd: widget.onEnd,
              ),
            ),
          ),
        ),
      ],
    );
  }
}

class _MemoryLabelPosition extends SingleChildLayoutDelegate {
  const _MemoryLabelPosition(this.anchor, this.offset);
  final Offset anchor;
  final double offset;

  @override
  BoxConstraints getConstraintsForChild(BoxConstraints constraints) =>
      constraints.loosen();

  @override
  Offset getPositionForChild(Size size, Size childSize) => positionDependentBox(
    size: size,
    childSize: childSize,
    target: anchor,
    preferBelow: false,
    verticalOffset: offset,
  );

  @override
  bool shouldRelayout(_MemoryLabelPosition oldDelegate) =>
      anchor != oldDelegate.anchor || offset != oldDelegate.offset;
}

class _PreferencesPanel extends StatefulWidget {
  const _PreferencesPanel({
    required this.config,
    required this.guard,
    required this.locked,
    required this.mirror,
    required this.onMirror,
    required this.onGradle,
  });
  final bool mirror;
  final ValueChanged<bool> onMirror;
  final VoidCallback onGradle;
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
    String? appIcon,
    String? darkAppIcon,
    bool? useDarkAppIcon,
    int? memory,
    String? motion,
    List<JavaRuntimeSetting>? javaRuntimes,
    String? games,
  }) async {
    if (saving) return;
    setState(() => saving = true);
    final config = widget.config;
    final next = AppSettings(
      language: language ?? config.language,
      appearance: appearance ?? config.appearance,
      appIcon: appIcon ?? config.appIcon,
      darkAppIcon: darkAppIcon ?? config.darkAppIcon,
      useDarkAppIcon: useDarkAppIcon ?? config.useDarkAppIcon,
      memoryMb: memory ?? config.memoryMb,
      motion: motion ?? config.motion,
      javaRuntimes: javaRuntimes ?? config.javaRuntimes,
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

  bool showJava = false;

  Future<void> setJava(int major, String path) async {
    final entries = [
      for (final runtime in widget.config.javaRuntimes)
        if (runtime.major != major) runtime,
      JavaRuntimeSetting(major: major, path: path),
    ]..sort((a, b) => a.major.compareTo(b.major));
    await save(javaRuntimes: entries);
  }

  Future<void> pickJava([int? expected]) => widget.guard(() async {
    final path = await getDirectoryPath(
      confirmButtonText: tr('Choose JDK', '选择 JDK'),
    );
    if (path == null || !mounted) return;
    final major = await javaRuntimeMajor(path: path);
    if (!mounted) return;
    if (expected != null && major != expected) {
      throw tr(
        'Choose Java $expected. This folder contains Java $major.',
        '请选择 Java $expected。此目录包含 Java $major。',
      );
    }
    await setJava(major, path);
  });

  Widget location(String title, String value, {int? java}) {
    Future<void> pickFolder() => widget.guard(() async {
      final path = await getDirectoryPath(
        confirmButtonText: tr('Choose', '选择'),
      );
      if (!mounted || path == null) return;
      final folder = _preview ? 'Dimensions Preview Games' : 'Dimensions Games';
      await move('$path${Platform.pathSeparator}$folder');
    });
    final automatic = java == null
        ? tr('Default folder', '默认目录')
        : tr('Automatic', '自动');
    return _SettingMenu<String>(
      glyph: java == null ? _folder : _coffee,
      title: title,
      subtitle: value.isEmpty ? automatic : value,
      enabled: java != null || !widget.locked,
      selected: value.isEmpty ? 'default' : 'custom',
      choices: {'default': automatic, 'custom': tr('Choose folder…', '选取文件夹…')},
      onChanged: (key) {
        if (key == 'custom') {
          java == null ? pickFolder() : pickJava(java);
        } else if (value.isNotEmpty) {
          java == null ? move('') : setJava(java, '');
        }
      },
    );
  }

  @override
  Widget build(BuildContext context) {
    final config = widget.config;
    final memory = editing ?? config.memoryMb.toDouble();
    final system = tr('System', '跟随系统');
    return AbsorbPointer(
      absorbing: saving,
      child: ListView(
        padding: const EdgeInsets.fromLTRB(16, 6, 16, 24),
        children: [
          _SettingsGroup(
            title: tr('Appearance', '外观'),
            children: [
              _Appearance(
                value: config.appearance,
                select: (v) => save(appearance: v),
              ),
              _AppIconPicker(
                title: tr('App icon', '应用图标'),
                value: config.appIcon,
                select: (v) => save(appIcon: v),
              ),
              MotionSize(
                duration: const Duration(milliseconds: 210),
                child: config.appearance == 'system'
                    ? _AppIconPicker(
                        title: tr('Dark mode app icon', '深色模式应用图标'),
                        value: config.darkAppIcon,
                        enabled: config.useDarkAppIcon,
                        toggle: (v) => save(useDarkAppIcon: v),
                        select: (v) => save(darkAppIcon: v),
                      )
                    : const SizedBox.shrink(),
              ),
              _SettingMenu<String>(
                glyph: _globe,
                separateFirst: true,
                title: tr('Language', '语言'),
                choices: {'system': system, 'zh': '简体中文', 'en': 'English'},
                selected: config.language,
                onChanged: (v) => save(language: v),
              ),
              _SettingMenu<String>(
                glyph: _activity,
                title: tr('Motion', '动画效果'),
                choices: {
                  'full': tr('Full', '完整'),
                  'reduced': tr('Reduced', '减弱'),
                  'off': tr('Off', '关闭'),
                },
                selected: config.motion,
                onChanged: (v) => save(motion: v),
              ),
            ],
          ),
          _SettingsGroup(
            title: tr('Runtime', '游戏运行'),
            children: [
              Padding(
                padding: const EdgeInsets.fromLTRB(16, 14, 16, 8),
                child: _MemorySlider(
                  title: tr('Memory for new instances', '新实例默认内存'),
                  value: memory,
                  onChanged: (v) => setState(() => editing = v),
                  onEnd: (v) => save(memory: v.round()),
                ),
              ),
              location(tr('Game files', '游戏目录'), config.games),
              PressSurface(
                shape: AppShape.none,
                fill: const Color(0x00000000),
                onPressed: () => setState(() => showJava = !showJava),
                child: ListRow(
                  leading: const GlyphIcon(_coffee, size: 20),
                  title: Text(tr('Java runtimes', 'Java 运行时')),
                  trailing: AnimatedRotation(
                    turns: showJava ? .25 : 0,
                    duration: context.motionDuration(
                      const Duration(milliseconds: 180),
                    ),
                    child: const GlyphIcon(Glyphs.chevronForward, size: 16),
                  ),
                ),
              ),
              MotionSize(
                duration: const Duration(milliseconds: 200),
                child: !showJava
                    ? const SizedBox.shrink()
                    : Column(
                        children: [
                          for (final runtime in config.javaRuntimes)
                            location(
                              'Java ${runtime.major}',
                              runtime.path,
                              java: runtime.major,
                            ),
                          Padding(
                            padding: const EdgeInsets.only(top: 4, bottom: 12),
                            child: TextButton.icon(
                              onPressed: () => pickJava(),
                              icon: const GlyphIcon(_plus, size: 18),
                              label: Text(tr('Add Java…', '添加 Java…')),
                            ),
                          ),
                        ],
                      ),
              ),
            ],
          ),
          _SettingsGroup(
            title: tr('Game downloads', '游戏下载'),
            children: [
              _SettingMenu<bool>(
                glyph: _download,
                title: tr('Preferred source', '优先下载源'),
                choices: const {true: 'BMCLAPI', false: 'Mojang'},
                selected: widget.mirror,
                onChanged: widget.onMirror,
              ),
              _NetworkOptions(guard: widget.guard),
            ],
          ),
          _SettingsGroup(
            title: tr('Developer tools', '开发工具'),
            children: [
              Card(
                onPressed: widget.onGradle,
                child: ListRow(
                  leading: const GlyphIcon(_terminal),
                  title: Text(tr('Gradle tasks', 'Gradle 任务')),
                  trailing: const GlyphIcon(Glyphs.chevronForward, size: 16),
                ),
              ),
            ],
          ),
        ],
      ),
    );
  }
}

const _globe = Glyph([
  GlyphCircle(12, 12, 9, role: GlyphRole.line),
  GlyphPath(
    'M3 12 H21 M12 3 C6 6 6 18 12 21 C18 18 18 6 12 3',
    role: GlyphRole.line,
  ),
]);
const _folder = Glyph([
  GlyphPath(
    'M3 6 Q3 4 5 4 H9 L12 7 H19 Q21 7 21 9 V18 Q21 20 19 20 H5 Q3 20 3 18 Z M3 10 H21',
    role: GlyphRole.line,
  ),
]);
const _coffee = Glyph([
  GlyphPath(
    'M4 9 H17 V14 Q17 19 12 19 H9 Q4 19 4 14 Z M17 10 H19 Q23 12 19 15 H17 M8 6 V3 M13 6 V3',
    role: GlyphRole.line,
  ),
]);
const _terminal = Glyph([
  GlyphPath('M4 6 L10 12 L4 18 M12 18 H20', role: GlyphRole.line),
]);

class _SettingsGroup extends StatelessWidget {
  const _SettingsGroup({this.title, required this.children});
  final String? title;
  final List<Widget> children;
  @override
  Widget build(BuildContext context) {
    final heading = title;
    final card = Surface(
      color: heading == null
          ? context.colorScheme.surfaceContainerLow
          : SurfaceLevel.card.colorOf(context.colorScheme),
      shape: AppShape.lg,
      clipBehavior: Clip.antiAlias,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: children,
      ),
    );
    if (heading == null) return card;
    return Padding(
      padding: const EdgeInsets.only(bottom: 16),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          InfoHeader(
            info: Info(label: heading),
            padding: const EdgeInsets.fromLTRB(12, 4, 12, 8),
          ),
          card,
        ],
      ),
    );
  }
}

// No source snapshot: keep the control live, and dispatch selections before
// the menu finishes closing rather than restoring a stale image of the row.
void _openMenu(BuildContext anchor, String label, WidgetBuilder builder) {
  final box = anchor.findRenderObject()! as RenderBox;
  final bounds = box.localToGlobal(Offset.zero) & box.size;
  Navigator.of(anchor).push(
    _MenuRoute(
      builder: builder,
      anchorOf: () => bounds,
      barrierLabel: label,
      instant: anchor.disableAnimations,
    ),
  );
}

class _MenuRoute extends AnchoredPopupRoute<void> {
  _MenuRoute({
    required super.builder,
    required super.anchorOf,
    required super.barrierLabel,
    required this.instant,
  });
  final bool instant;
  @override
  Duration get transitionDuration =>
      instant ? Duration.zero : super.transitionDuration;
  @override
  Duration get reverseTransitionDuration =>
      instant ? Duration.zero : super.reverseTransitionDuration;
}

class _SettingMenu<T> extends StatelessWidget {
  const _SettingMenu({
    required this.title,
    this.glyph,
    required this.selected,
    required this.choices,
    required this.onChanged,
    this.subtitle,
    this.enabled = true,
    this.separateFirst = false,
  });
  final String title;
  final Glyph? glyph;
  final String? subtitle;
  final T selected;
  final Map<T, String> choices;
  final bool separateFirst;
  final ValueChanged<T> onChanged;
  final bool enabled;
  @override
  Widget build(BuildContext context) {
    final value = subtitle ?? choices[selected]!;
    return ListRow(
      leading: glyph == null ? null : GlyphIcon(glyph!, size: 20),
      minHeight: 52,
      title: Text(title),
      trailing: Builder(
        builder: (anchor) => Semantics(
          label: title,
          child: PressSurface(
            shape: AppShape.md,
            fill: context.colorScheme.surfaceContainerHigh,
            padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 7),
            onPressed: !enabled
                ? null
                : () => _openMenu(
                    anchor,
                    title,
                    (_) => PopupMenu(
                      items: [
                        for (final (index, item) in choices.entries.indexed)
                          PopupMenuItem(
                            section: separateFirst && index == 1
                                ? const PopupMenuSection()
                                : null,
                            label: item.value,
                            checked: item.key == selected,
                            onPressed: () => onChanged(item.key),
                          ),
                      ],
                    ),
                  ),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              spacing: 6,
              children: [
                Flexible(
                  child: Text(
                    value,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: context.listSubtitleStyle,
                  ),
                ),
                const GlyphIcon(Glyphs.chevronDown, size: 14),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class _RightHalf extends CustomClipper<Rect> {
  const _RightHalf();
  @override
  Rect getClip(Size size) =>
      Rect.fromLTWH(size.width / 2, 0, size.width / 2, size.height);
  @override
  bool shouldReclip(_RightHalf oldClipper) => false;
}

class _NetworkOptions extends StatefulWidget {
  const _NetworkOptions({required this.guard});
  final _Guard guard;
  @override
  State<_NetworkOptions> createState() => _NetworkOptionsState();
}

class _NetworkOptionsState extends State<_NetworkOptions> {
  late Future<DownloadSettings> current = downloadSettings(preview: _preview);
  DownloadSettings? saved;
  bool saving = false;
  Future<void> update(
    DownloadSettings config, {
    String? proxy,
    bool? offline,
  }) async {
    if (saving) return;
    final next = DownloadSettings(
      proxy: proxy ?? config.proxy,
      offline: offline ?? config.offline,
    );
    if (next == config) return;
    setState(() => saving = true);
    try {
      await widget.guard(() async {
        await saveDownloadSettings(preview: _preview, value: next);
        if (mounted) setState(() => saved = next);
      });
    } finally {
      if (mounted) setState(() => saving = false);
    }
  }

  Future<void> custom(DownloadSettings config, String value) async {
    final input = TextEditingController(text: value);
    final result = await showFloatingDialog<String>(
      context: context,
      child: AlertDialog(
        title: tr('HTTP or HTTPS proxy', 'HTTP 或 HTTPS 代理'),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context),
            child: Text(tr('Cancel', '取消')),
          ),
          TextButton(
            onPressed: () => Navigator.pop(context, input.text.trim()),
            child: Text(tr('Save', '保存')),
          ),
        ],
        child: TextField(
          controller: input,
          autofocus: true,
          decoration: const InputDecoration(hintText: 'http://127.0.0.1:8080'),
        ),
      ),
    );
    input.dispose();
    if (mounted && result != null) await update(config, proxy: result);
  }

  @override
  Widget build(BuildContext context) => FutureBuilder<DownloadSettings>(
    future: current,
    builder: (context, snapshot) {
      if (snapshot.hasError) {
        return ListRow(
          title: Text(_message(snapshot.error!)),
          trailing: TextButton(
            onPressed: () => setState(() {
              current = downloadSettings(preview: _preview);
            }),
            child: Text(tr('Retry', '重试')),
          ),
        );
      }
      final config = saved ?? snapshot.data;
      if (config == null) {
        return const SizedBox(
          height: 112,
          child: Center(child: ActivityIndicator.page()),
        );
      }
      final proxy = config.proxy;
      final kind = proxy.isEmpty || proxy == 'system'
          ? 'system'
          : proxy == 'direct'
          ? 'direct'
          : 'custom';
      return AbsorbPointer(
        absorbing: saving,
        child: Column(
          children: [
            _SettingMenu<String>(
              glyph: _globe,
              title: tr('Download proxy', '下载代理'),
              selected: kind,
              choices: {
                'system': tr('System', '跟随系统'),
                'direct': tr('Direct', '直连'),
                'custom': tr('Custom…', '自定义…'),
              },
              subtitle: kind == 'custom' ? proxy : null,
              onChanged: (v) {
                if (v == 'custom') {
                  custom(config, kind == 'custom' ? proxy : '');
                } else {
                  update(config, proxy: v);
                }
              },
            ),
            ListRow(
              minHeight: 54,
              leading: const GlyphIcon(_folder, size: 20),
              title: Text(tr('Use cached files only', '仅使用已缓存的文件')),
              trailing: Switch(
                value: config.offline,
                onChanged: (v) => update(config, offline: v),
              ),
            ),
          ],
        ),
      );
    },
  );
}

String _activeAppIcon(AppSettings config, Brightness system) =>
    config.appearance == 'system' &&
        config.useDarkAppIcon &&
        system == Brightness.dark
    ? config.darkAppIcon
    : config.appIcon;

final _iconFolder = File(Platform.resolvedExecutable).parent.uri
    .resolve(Platform.isMacOS ? '../Resources/icons/' : 'data/icons/');

Future<void> _applyAppIcon(String id) async {
  const channel = MethodChannel('dev.krlite.dimensions/icon');
  final path = _iconFolder.resolve('$id.${Platform.isWindows ? 'ico' : 'png'}');
  if (await channel.invokeMethod<bool>('set', path.toFilePath()) != true) {
    throw tr('Could not change the app icon.', '无法更改应用图标。');
  }
}

class _AppIconPicker extends StatelessWidget {
  const _AppIconPicker({
    required this.title,
    required this.value,
    required this.select,
    this.enabled = true,
    this.toggle,
  });
  final String title;
  final bool enabled;
  final ValueChanged<bool>? toggle;
  final String value;
  final ValueChanged<String> select;

  @override
  Widget build(BuildContext context) {
    final names = {
      'obsidian': tr('Obsidian', '黑曜石'),
      'black_wool': tr('Black Wool', '黑色羊毛'),
      'blackstone': tr('Blackstone', '黑石'),
      'bedrock': tr('Bedrock', '基岩'),
      'andesite': tr('Andesite', '安山岩'),
      'diorite': tr('Diorite', '闪长岩'),
      'calcite': tr('Calcite', '方解石'),
      'white_wool': tr('White Wool', '白色羊毛'),
    };
    return Padding(
      padding: const EdgeInsets.fromLTRB(12, 4, 12, 8),
      child: Column(
        spacing: 8,
        children: [
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 4),
            child: Row(
              children: [
                Expanded(child: Text(title, style: context.listTitleStyle)),
                if (enabled)
                  Text(names[value]!, style: context.listSubtitleStyle),
                if (toggle != null) ...[
                  const SizedBox(width: 8),
                  Semantics(
                    label: title,
                    child: Switch(value: enabled, onChanged: toggle),
                  ),
                ],
              ],
            ),
          ),
          AnimatedOpacity(
            opacity: enabled ? 1 : .38,
            duration: context.motionDuration(const Duration(milliseconds: 160)),
            child: LayoutBuilder(
              builder: (context, constraints) {
                const gap = 4.0;
                final side =
                    (constraints.maxWidth - gap * (names.length - 1)) /
                    names.length;
                // Inset + corner radius of the generated platform tile, in 1024ths.
                final center = Platform.isMacOS
                    ? 285
                    : Platform.isWindows
                    ? 176
                    : 240;
                final shape = RoundedRectangleBorder(
                  borderRadius: BorderRadius.circular(side * center / 1024),
                );
                return Row(
                  spacing: gap,
                  children: [
                    for (final entry in names.entries)
                      Expanded(
                        child: Tooltip(
                          message: entry.value,
                          child: Semantics(
                            label: entry.value,
                            child: PressSurface(
                              shape: shape,
                              selected: entry.key == value,
                              side: entry.key == value
                                  ? BorderSide(
                                      color: context.colorScheme.primary,
                                      width: 2,
                                    )
                                  : BorderSide.none,
                              fill: const Color(0x00000000),
                              onPressed: enabled
                                  ? () {
                                      if (entry.key != value) select(entry.key);
                                    }
                                  : null,
                              child: AspectRatio(
                                aspectRatio: 1,
                                child: Image.file(
                                  File.fromUri(
                                    _iconFolder.resolve('${entry.key}.png'),
                                  ),
                                  cacheWidth: 128,
                                  excludeFromSemantics: true,
                                ),
                              ),
                            ),
                          ),
                        ),
                      ),
                  ],
                );
              },
            ),
          ),
        ],
      ),
    );
  }
}

class _Appearance extends StatelessWidget {
  const _Appearance({required this.value, required this.select});
  final String value;
  final ValueChanged<String> select;
  static final light = _theme(Brightness.light).colorScheme;
  static final dark = _theme(Brightness.dark).colorScheme;
  @override
  Widget build(BuildContext context) {
    final colors = context.colorScheme;
    return Padding(
      padding: const EdgeInsets.all(12),
      child: Row(
        spacing: 8,
        children: [
          for (final (key, label) in [
            ('system', tr('System', '跟随系统')),
            ('light', tr('Light', '浅色')),
            ('dark', tr('Dark', '深色')),
          ])
            Expanded(
              child: PressSurface(
                shape: AppShape.all(13),
                selected: value == key,
                onPressed: () => select(key),
                fill: value == key
                    ? colors.primaryContainer
                    : colors.surfaceContainerLow,
                padding: const EdgeInsets.all(7),
                child: Column(
                  spacing: 6,
                  children: [
                    ClipRRect(
                      borderRadius: BorderRadius.circular(8),
                      child: SizedBox(
                        height: 55,
                        child: Stack(
                          fit: StackFit.expand,
                          children: [
                            _mini(key == 'dark' ? dark : light),
                            if (key == 'system')
                              ClipRect(
                                clipper: const _RightHalf(),
                                child: _mini(dark),
                              ),
                          ],
                        ),
                      ),
                    ),
                    Text(
                      label,
                      style: AppTextStyle.footnote
                          .of(context, emphasized: key == value)
                          .copyWith(
                            color: key == value
                                ? colors.onPrimaryContainer
                                : colors.onSurface,
                          ),
                    ),
                  ],
                ),
              ),
            ),
        ],
      ),
    );
  }

  Widget _mini(ColorScheme colors) => ColoredBox(
    color: SurfaceLevel.page.colorOf(colors),
    child: Padding(
      padding: const EdgeInsets.all(7),
      child: Column(
        spacing: 4,
        children: [
          Center(
            child: Container(
              width: 26,
              height: 6,
              decoration: ShapeDecoration(
                shape: AppShape.full,
                color: colors.primary,
              ),
            ),
          ),
          Expanded(
            child: Row(
              spacing: 4,
              children: [
                for (final flex in [2, 3])
                  Expanded(
                    flex: flex,
                    child: Container(
                      decoration: ShapeDecoration(
                        shape: AppShape.all(4),
                        color: SurfaceLevel.card.colorOf(colors),
                      ),
                    ),
                  ),
              ],
            ),
          ),
        ],
      ),
    ),
  );
}
