part of 'main.dart';

class _SettingHeading extends StatelessWidget {
  const _SettingHeading(this.icon, this.title, {required this.trailing});
  final Glyph icon;
  final String title;
  final List<Widget> trailing;

  @override
  Widget build(BuildContext context) => ConstrainedBox(
    constraints: const BoxConstraints(minHeight: 40),
    child: Row(
      children: [
        GlyphIcon(icon, size: 20),
        const SizedBox(width: 8),
        Expanded(child: Text(title, style: context.listTitleStyle)),
        const SizedBox(width: 8),
        ...trailing,
      ],
    ),
  );
}

// Prism exposes percentages. Keep its pointer handling, but give keyboard and
// accessibility actions one focus stop and the same discrete values.
class _SettingSlider extends StatelessWidget {
  const _SettingSlider({
    required this.label,
    required this.unit,
    required this.slider,
  });

  final String label;
  final String unit;
  final Slider slider;

  @override
  Widget build(BuildContext context) {
    final divisions = slider.divisions!;
    final step = (slider.max - slider.min) / divisions;
    final position = (slider.value - slider.min) / step;
    // A typed memory value can fall between ticks. Snap after moving, like Prism.
    double adjacent(int direction) =>
        slider.min + (position + direction).round().clamp(0, divisions) * step;
    final lower = adjacent(-1);
    final higher = adjacent(1);
    String format(double value) => '${value.round()}$unit';
    void adjust(double value) {
      if (value == slider.value) return;
      slider.onChanged!(value);
      slider.onChangeEnd?.call(value);
    }

    final rtl = Directionality.of(context) == TextDirection.rtl;
    return FocusRing(
      shape: AppShape.sm,
      standsOff: true,
      child: CallbackShortcuts(
        bindings: {
          const SingleActivator(LogicalKeyboardKey.arrowLeft): () =>
              adjust(rtl ? higher : lower),
          const SingleActivator(LogicalKeyboardKey.arrowRight): () =>
              adjust(rtl ? lower : higher),
        },
        child: Semantics(
          container: true,
          slider: true,
          enabled: true,
          label: label,
          value: format(slider.value),
          increasedValue: format(higher),
          decreasedValue: format(lower),
          onIncrease: higher == slider.value ? null : () => adjust(higher),
          onDecrease: lower == slider.value ? null : () => adjust(lower),
          child: Focus(
            child: ExcludeFocus(child: ExcludeSemantics(child: slider)),
          ),
        ),
      ),
    );
  }
}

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
        _SettingHeading(
          Tabler.memory,
          widget.title,
          trailing: [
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
            child: _SettingSlider(
              label: widget.title,
              unit: ' MB',
              slider: Slider(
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
    String? accent,
    int? customHue,
    String? appIcon,
    String? darkAppIcon,
    bool? useDarkAppIcon,
    int? memory,
    String? motion,
    List<JavaRuntimeSetting>? javaRuntimes,
  }) => write(
    () => settingsPatch(
      preview: _preview,
      patch: AppSettingsPatch(
        language: language,
        appearance: appearance,
        accent: accent,
        customHue: customHue,
        appIcon: appIcon,
        darkAppIcon: darkAppIcon,
        useDarkAppIcon: useDarkAppIcon,
        memoryMb: memory,
        motion: motion,
        javaRuntimes: javaRuntimes,
      ),
    ),
  );

  Future<void> write(
    Future<AppSettings> Function() command, {
    bool refreshOnError = false,
  }) async {
    if (saving) return;
    setState(() => saving = true);
    try {
      await widget.guard(() async {
        try {
          _preferences.value = await pendingWrites.run(command);
        } catch (e) {
          if (refreshOnError && _isBridgeError(e)) {
            _preferences.value = await settingsGet(preview: _preview);
          }
          rethrow;
        }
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
    final expectedSource = widget.config.games;
    if (destination == expectedSource) return;
    final label = destination.isEmpty
        ? t.preferences.defaultFolderDescription
        : destination;
    final ok = await showAppDialog<bool>(
      context: context,
      child: AlertDialog(
        title: t.preferences.confirmMoveGameFiles,
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: Text(t.common.cancel),
          ),
          TextButton(
            onPressed: () => Navigator.pop(context, true),
            child: Text(t.preferences.move),
          ),
        ],
        child: Text(t.preferences.moveGameFilesWarning(label: label)),
      ),
    );
    if (ok != true || !mounted) return;
    await write(
      () => relocateGames(
        preview: _preview,
        expectedSource: expectedSource,
        destination: destination,
      ),
      refreshOnError: true,
    );
  }

  bool showJava = false;

  Future<void> setJava(int major, String path) => save(
    javaRuntimes: [JavaRuntimeSetting(major: major, path: path)],
  );

  Future<void> pickJava([int? expected]) => widget.guard(() async {
    final path = await getDirectoryPath(confirmButtonText: t.common.chooseJdk);
    if (path == null || !mounted) return;
    final major = await javaRuntimeMajor(path: path);
    if (!mounted) return;
    if (expected != null && major != expected) {
      throw t.preferences.wrongJavaVersion(expected: expected, major: major);
    }
    await setJava(major, path);
  });

  Widget location(String title, String value, {int? java}) {
    Future<void> pickFolder() => widget.guard(() async {
      final path = await getDirectoryPath(
        confirmButtonText: t.preferences.choose,
      );
      if (!mounted || path == null) return;
      final folder = _preview ? 'Dimensions Preview Games' : 'Dimensions Games';
      await move('$path${Platform.pathSeparator}$folder');
    });
    final automatic = java == null
        ? t.preferences.defaultFolder
        : t.preferences.automatic;
    return _SettingMenu<String>(
      glyph: java == null ? Tabler.folder : Tabler.coffee,
      title: title,
      subtitle: value.isEmpty ? automatic : value,
      enabled: java != null || !widget.locked,
      selected: value.isEmpty ? 'default' : 'custom',
      choices: {'default': automatic, 'custom': t.preferences.chooseFolder},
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
    final system = t.preferences.system;
    return AbsorbPointer(
      absorbing: saving,
      child: ListView(
        padding: const EdgeInsets.fromLTRB(16, _drawerHeaderHeight + 6, 16, 24),
        children: [
          _SettingsGroup(
            title: t.preferences.appearance,
            children: [
              _Appearance(
                value: config.appearance,
                select: (v) => save(appearance: v),
              ),
              ValueListenableBuilder<int?>(
                valueListenable: _huePreview,
                builder: (_, hue, _) => _AccentPicker(
                  selected: Accent.values.byName(config.accent),
                  hue: hue ?? config.customHue,
                  select: (option) {
                    if (option.name != config.accent) {
                      unawaited(save(accent: option.name));
                    }
                  },
                  commit: (value) async {
                    try {
                      if (value != config.customHue) {
                        await save(customHue: value);
                      }
                    } finally {
                      _huePreview.value = null;
                    }
                  },
                ),
              ),
              _AppIconPicker(
                title: t.preferences.appIcon,
                value: config.appIcon,
                select: (v) => save(appIcon: v),
              ),
              MotionSize(
                duration: const Duration(milliseconds: 210),
                child: config.appearance == 'system'
                    ? _AppIconPicker(
                        title: t.preferences.darkModeAppIcon,
                        value: config.darkAppIcon,
                        enabled: config.useDarkAppIcon,
                        toggle: (v) => save(useDarkAppIcon: v),
                        select: (v) => save(darkAppIcon: v),
                      )
                    : const SizedBox.shrink(),
              ),
              _SettingMenu<String>(
                glyph: Tabler.world,
                separateFirst: true,
                title: t.preferences.language,
                choices: {'system': system, 'zh': '简体中文', 'en': 'English'},
                selected: config.language,
                onChanged: (v) => save(language: v),
              ),
              _SettingMenu<String>(
                glyph: Tabler.activity,
                title: t.preferences.motion,
                choices: {
                  'full': t.preferences.full,
                  'reduced': t.preferences.reduced,
                  'off': t.preferences.off,
                },
                selected: config.motion,
                onChanged: (v) => save(motion: v),
              ),
            ],
          ),
          _SettingsGroup(
            title: t.preferences.runtime,
            children: [
              Padding(
                padding: const EdgeInsets.fromLTRB(16, 14, 16, 8),
                child: _MemorySlider(
                  title: t.preferences.memoryForNewInstances,
                  value: memory,
                  onChanged: (v) => setState(() => editing = v),
                  onEnd: (v) => save(memory: v.round()),
                ),
              ),
              location(t.preferences.gameDirectory, config.games),
              ChoiceSurface(
                shape: AppShape.none,
                fill: const Color(0x00000000),
                onPressed: () => setState(() => showJava = !showJava),
                child: ListRow(
                  leading: const GlyphIcon(Tabler.coffee, size: 20),
                  title: Text(t.preferences.javaRuntimes),
                  trailing: AnimatedRotation(
                    turns: showJava ? .25 : 0,
                    duration: context.motionDuration(
                      const Duration(milliseconds: 180),
                    ),
                    child: const GlyphIcon(Tabler.chevronRight, size: 16),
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
                              icon: const GlyphIcon(Tabler.plus, size: 18),
                              label: Text(t.preferences.addJava),
                            ),
                          ),
                        ],
                      ),
              ),
            ],
          ),
          _SettingsGroup(
            title: t.preferences.gameDownloads,
            children: [
              _SettingMenu<bool>(
                glyph: Tabler.download,
                title: t.preferences.preferredSource,
                choices: const {true: 'BMCLAPI', false: 'Mojang'},
                selected: widget.mirror,
                onChanged: widget.onMirror,
              ),
              _NetworkOptions(guard: widget.guard),
            ],
          ),
          _SettingsGroup(
            title: t.preferences.developerTools,
            children: [
              ChoiceSurface(
                fill: Colors.transparent,
                shape: AppShape.none,
                onPressed: widget.onGradle,
                child: ListRow(
                  leading: const GlyphIcon(Tabler.terminal),
                  title: Text(t.preferences.gradleTasks),
                  trailing: const GlyphIcon(Tabler.chevronRight, size: 16),
                ),
              ),
            ],
          ),
        ],
      ),
    );
  }
}

class _SettingsGroup extends StatelessWidget {
  const _SettingsGroup({this.title, required this.children});
  final String? title;
  final List<Widget> children;
  @override
  Widget build(BuildContext context) {
    final heading = title;
    final card = Surface(
      color: SurfaceLevel.card.colorOf(context.colorScheme),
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
    SelectionMenuRoute<void>(
      builder: builder,
      anchorOf: () => bounds,
      barrierLabel: label,
      instant: anchor.disableAnimations,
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
    this.separateFirst = false,
  });
  final String title;
  final Glyph glyph;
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
      leading: GlyphIcon(glyph, size: 20),
      minHeight: 52,
      title: Text(title),
      trailing: Builder(
        builder: (anchor) => Semantics(
          label: title,
          child: ChoiceSurface(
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
                const GlyphIcon(Tabler.chevronDown, size: 14),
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
        await pendingWrites.run(
          () => saveDownloadSettings(preview: _preview, value: next),
        );
        if (mounted) setState(() => saved = next);
      });
    } finally {
      if (mounted) setState(() => saving = false);
    }
  }

  Future<void> custom(DownloadSettings config, String value) async {
    final input = TextEditingController(text: value);
    final result = await showAppDialog<String>(
      context: context,
      child: AlertDialog(
        title: t.preferences.httpOrHttpsProxy,
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context),
            child: Text(t.common.cancel),
          ),
          TextButton(
            onPressed: () => Navigator.pop(context, input.text.trim()),
            child: Text(t.common.save),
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
            child: Text(t.common.retry),
          ),
        );
      }
      final config = saved ?? snapshot.data;
      if (config == null) {
        return const SizedBox(
          height: 112,
          child: Center(child: AppActivity.page()),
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
              glyph: Tabler.world,
              title: t.preferences.downloadProxy,
              selected: kind,
              choices: {
                'system': t.preferences.system,
                'direct': t.preferences.direct,
                'custom': t.preferences.customProxy,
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
              leading: const GlyphIcon(Tabler.folder, size: 20),
              title: Text(t.preferences.useCachedFilesOnly),
              trailing: Semantics(
                container: true,
                child: Switch(
                  semanticLabel: t.preferences.useCachedFilesOnly,
                  value: config.offline,
                  onChanged: (v) => update(config, offline: v),
                ),
              ),
            ),
          ],
        ),
      );
    },
  );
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
      'obsidian': t.preferences.obsidian,
      'black_wool': t.preferences.blackWool,
      'blackstone': t.preferences.blackstone,
      'bedrock': t.preferences.bedrock,
      'andesite': t.preferences.andesite,
      'diorite': t.preferences.diorite,
      'calcite': t.preferences.calcite,
      'white_wool': t.preferences.whiteWool,
    };
    return Padding(
      padding: const EdgeInsets.fromLTRB(12, 4, 12, 8),
      child: Column(
        spacing: 8,
        children: [
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 4),
            child: _SettingHeading(
              toggle == null ? Tabler.appWindow : Tabler.moon,
              title,
              trailing: [
                if (enabled)
                  Text(names[value]!, style: context.listSubtitleStyle),
                if (toggle != null) ...[
                  const SizedBox(width: 8),
                  Semantics(
                    container: true,
                    child: Switch(
                      semanticLabel: title,
                      value: enabled,
                      onChanged: toggle,
                    ),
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
                                child: AppIconPreview(
                                  block: entry.key,
                                  seed: _currentSeed(_preferences.value),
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
  @override
  Widget build(BuildContext context) {
    final colors = context.colorScheme;
    final seed = _currentSeed(_preferences.value);
    ColorScheme palette(Brightness brightness) =>
        colors.brightness == brightness
        ? colors
        : appTheme(
            brightness,
            seed: seed,
            material: AppMaterial.of(context),
          ).colorScheme;
    final light = palette(Brightness.light);
    final dark = palette(Brightness.dark);
    return Padding(
      padding: const EdgeInsets.all(12),
      child: Row(
        spacing: 8,
        children: [
          for (final (key, label) in [
            ('system', t.preferences.system),
            ('light', t.preferences.light),
            ('dark', t.preferences.dark),
          ])
            Expanded(
              child: ChoiceSurface(
                shape: AppShape.all(13),
                selected: value == key,
                onPressed: () => select(key),
                fill: colors.choiceFill(value == key),
                padding: const EdgeInsets.all(7),
                child: Column(
                  spacing: 6,
                  children: [
                    ClipRRect(
                      borderRadius: BorderRadius.circular(8),
                      child: AspectRatio(
                        aspectRatio: 16 / 10,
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
