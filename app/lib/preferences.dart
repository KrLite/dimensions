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

  @override
  Widget build(BuildContext context) {
    final text = '${widget.value.round()} MB';
    return Column(
      children: [
        Row(
          children: [
            Expanded(child: Text(widget.title, style: context.listTitleStyle)),
            Text(text, style: context.listSubtitleStyle),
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
      appIcon: appIcon ?? config.appIcon,
      darkAppIcon: darkAppIcon ?? config.darkAppIcon,
      useDarkAppIcon: useDarkAppIcon ?? config.useDarkAppIcon,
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

  Widget location(String title, String value, {int? java, bool last = false}) {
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

    Future<void> pick() => widget.guard(() async {
      final path = await getDirectoryPath(
        confirmButtonText: tr('Choose', '选择'),
      );
      if (!mounted || path == null) return;
      final folder = _preview ? 'Dimensions Preview Games' : 'Dimensions Games';
      await change(
        java == null ? '$path${Platform.pathSeparator}$folder' : path,
      );
    });
    final automatic = java == null
        ? tr('Default folder', '默认目录')
        : tr('Automatic', '自动');
    return _SettingMenu<String>(
      last: last,
      glyph: java == null ? _folder : _coffee,
      title: title,
      subtitle: value.isEmpty ? automatic : value,
      enabled: !locked,
      selected: value.isEmpty ? 'default' : 'custom',
      choices: {'default': automatic, 'custom': tr('Choose folder…', '选取文件夹…')},
      onChanged: (key) {
        if (key == 'custom') {
          pick();
        } else if (value.isNotEmpty) {
          change('');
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
              AnimatedSize(
                duration: context.motionDuration(
                  const Duration(milliseconds: 210),
                ),
                curve: Curves.easeOutCubic,
                alignment: Alignment.topCenter,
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
                last: true,
                title: tr('Language', '语言'),
                choices: {'system': system, 'zh': '简体中文', 'en': 'English'},
                selected: config.language,
                onChanged: (v) => save(language: v),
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
              location('Java 21', config.java21, java: 21),
              location('Java 25', config.java25, java: 25, last: true),
            ],
          ),
          _SettingsGroup(
            title: tr('Game downloads', '游戏下载'),
            children: [
              _SettingMenu<bool>(
                glyph: _download,
                first: true,
                title: tr('Download source', '下载源'),
                choices: {
                  true: tr(
                    'BMCLAPI with Mojang fallback',
                    '优先 BMCLAPI，失败时使用 Mojang',
                  ),
                  false: 'Mojang',
                },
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
  const _SettingsGroup({required this.title, required this.children});
  final String title;
  final List<Widget> children;
  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(bottom: 16),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        InfoHeader(
          info: Info(label: title),
          padding: const EdgeInsets.fromLTRB(12, 4, 12, 8),
        ),
        Surface(
          color: SurfaceLevel.card.colorOf(context.colorScheme),
          shape: AppShape.lg,
          clipBehavior: Clip.antiAlias,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: children,
          ),
        ),
      ],
    ),
  );
}

class _SettingMenu<T> extends StatelessWidget {
  const _SettingMenu({
    required this.title,
    required this.glyph,
    required this.selected,
    required this.choices,
    required this.onChanged,
    this.subtitle,
    this.enabled = true,
    this.first = false,
    this.last = false,
  });
  final String title;
  final Glyph glyph;
  final String? subtitle;
  final T selected;
  final Map<T, String> choices;
  final bool first, last;
  final ValueChanged<T> onChanged;
  final bool enabled;
  @override
  Widget build(BuildContext context) => PopupAnchor(
    // PopupAnchor snapshots the target outside the group's clip.
    bare: true,
    targetBuilder: (open) => PressSurface(
      shape: AppShape.vertical(
        top: first ? AppCorner.lg : 0,
        bottom: last ? AppCorner.lg : 0,
      ),
      fill: const Color(0x00000000),
      onPressed: enabled ? open : null,
      child: ListRow(
        leading: GlyphIcon(glyph, size: 20),
        minHeight: 58,
        title: Text(title),
        subtitle: Text(
          subtitle ?? choices[selected]!,
          maxLines: 2,
          overflow: TextOverflow.ellipsis,
        ),
        trailing: const GlyphIcon(Glyphs.chevronDown, size: 16),
      ),
    ),
    popupBuilder: (_) => PopupMenu(
      items: [
        for (final item in choices.entries)
          PopupMenuItem(
            label: item.value,
            checked: item.key == selected,
            onPressed: () => onChanged(item.key),
          ),
      ],
    ),
  );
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
        if (mounted) setState(() => current = Future.value(next));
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
            onPressed: () =>
                setState(() => current = downloadSettings(preview: _preview)),
            child: Text(tr('Retry', '重试')),
          ),
        );
      }
      final config = snapshot.data;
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
