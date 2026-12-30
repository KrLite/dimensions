part of 'main.dart';

const _characters = [
  'Alex',
  'Ari',
  'Efe',
  'Kai',
  'Makena',
  'Noor',
  'Steve',
  'Sunny',
  'Zuri',
];

// Java's UUID fallback needs both textures for all nine characters. Offline
// presets show each character once, with their default arms.
const _wideSkins = [
  ['Steve', 'Ari', 'Kai'],
  ['Sunny', 'Zuri'],
];
const _slimSkins = [
  ['Alex', 'Efe'],
  ['Makena', 'Noor'],
];

bool _slimPreset(String name) =>
    _slimSkins.any((row) => row.any((s) => s.toLowerCase() == name));

AssetImage _builtin(String name, bool slim) => AssetImage(
  'assets/skins/${slim ? 'slim' : 'wide'}/${name.toLowerCase()}.png',
);

// Java's UUID.hashCode() folds four signed words; default skins are grouped
// by arm width. This is also available when the profile service is offline.
AssetImage _javaDefault(String id) {
  var hash = 0;
  for (var i = 0; i < 32; i += 8) {
    hash ^= int.parse(id.substring(i, i + 8), radix: 16);
  }
  final index = hash.toSigned(32) % (_characters.length * 2);
  return _builtin(
    _characters[index % _characters.length],
    index < _characters.length,
  );
}

ImageProvider _skinProvider(OfflineSkin skin) => skin.path == null
    ? _builtin(skin.name, _slimPreset(skin.name))
    : FileImage(File(skin.path!));

class _SkinFace extends StatefulWidget {
  const _SkinFace(this.source, {super.key, required this.size});
  final ImageProvider source;
  final double size;
  @override
  State<_SkinFace> createState() => _SkinFaceState();
}

class _SkinFaceState extends State<_SkinFace> {
  ImageStream? stream;
  ImageInfo? frame;
  late final listener = ImageStreamListener((image, _) {
    frame?.dispose();
    setState(() => frame = image);
  });
  @override
  void initState() {
    super.initState();
    listen();
  }

  @override
  void didUpdateWidget(_SkinFace old) {
    super.didUpdateWidget(old);
    if (widget.source != old.source) listen();
  }

  void listen() {
    stream?.removeListener(listener);
    stream = widget.source.resolve(ImageConfiguration.empty)
      ..addListener(listener);
  }

  @override
  void dispose() {
    stream?.removeListener(listener);
    frame?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ClipRRect(
    borderRadius: BorderRadius.circular(6),
    child: SizedBox.square(
      dimension: widget.size,
      child: frame == null
          ? null
          : CustomPaint(painter: _HeadPainter(frame!.image)),
    ),
  );
}

class _SkinPicker extends StatefulWidget {
  const _SkinPicker({required this.id, required this.initial});
  final String id;
  final OfflineSkin initial;
  @override
  State<_SkinPicker> createState() => _SkinPickerState();
}

class _SkinPickerState extends State<_SkinPicker> {
  static final _arms = RegExp(r'[(（](.+)[)）]$');
  late String name = widget.initial.name;
  late bool slim = name.isEmpty ? widget.initial.slim : _slimPreset(name);
  final lastChoice = {false: 'steve', true: 'alex'};

  void model(bool next) {
    if (saving || slim == next) return;
    setState(() {
      if (name.isNotEmpty) {
        lastChoice[slim] = name;
        name = lastChoice[next]!;
      }
      slim = next;
      error = null;
    });
  }

  String? upload;
  String? error;
  bool saving = false;
  ImageProvider? custom;
  @override
  void initState() {
    super.initState();
    if (widget.initial.path != null) custom = _skinProvider(widget.initial);
  }

  Future<void> choose() async {
    final file = await openFile(
      acceptedTypeGroups: const [
        XTypeGroup(label: 'PNG', extensions: ['png']),
      ],
    );
    if (file == null || !mounted || saving) return;
    final invalid = t.skins.invalidSkin;
    try {
      // Check dimensions before handing a local file to the image decoder.
      // The core revalidates the full PNG on save, including its checksum.
      if (await file.length() > 1024 * 1024) throw const FormatException();
      final bytes = await file.readAsBytes();
      final header = ByteData.sublistView(bytes);
      if (bytes.length < 33 ||
          header.getUint32(0) != 0x89504e47 ||
          header.getUint32(4) != 0x0d0a1a0a ||
          header.getUint32(16) != 64 ||
          !const [32, 64].contains(header.getUint32(20))) {
        throw const FormatException();
      }
      if (!mounted || saving) return;
      final image = MemoryImage(bytes);
      var valid = true;
      await precacheImage(image, context, onError: (_, _) => valid = false);
      if (!mounted || saving) return;
      if (!valid) throw const FormatException();
      setState(() {
        custom = image;
        upload = file.path;
        name = '';
        error = null;
      });
    } on FormatException {
      if (mounted && !saving) setState(() => error = invalid);
    } on FileSystemException catch (e) {
      if (mounted && !saving) setState(() => error = _message(e));
    }
  }

  void cancel() {
    if (!saving && ModalRoute.isCurrentOf(context) == true) {
      Navigator.pop(context);
    }
  }

  Future<void> save() async {
    final route = ModalRoute.of<OfflineSkin>(context)!;
    if (saving || !route.isCurrent) return;
    setState(() {
      saving = true;
      error = null;
    });
    try {
      final next = await pendingWrites.run(
        () => setOfflineSkin(
          preview: _preview,
          id: widget.id,
          name: name,
          slim: slim,
          path: name.isEmpty ? upload : null,
        ),
      );
      if (next.path != null && upload != null) {
        await _skinProvider(next).evict();
      }
      if (!mounted || !route.isActive) return;
      if (route.isCurrent) {
        Navigator.pop(context, next);
      } else {
        // A quit prompt may be above us. Complete only the picker.
        Navigator.removeRoute(context, route, next);
      }
    } catch (e) {
      if (!_isBridgeError(e)) rethrow;
      if (!mounted) return;
      setState(() {
        saving = false;
        error = _message(e);
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final colors = context.colorScheme;
    final presets = slim ? _slimSkins : _wideSkins;
    final models = {
      false: t.skins.steveStandardArms,
      true: t.skins.alexThinArms,
    };
    Widget option(String key, String label, ImageProvider image) {
      final selected = name == key;
      return Expanded(
        child: ChoiceSurface(
          selected: selected,
          shape: AppShape.all(14),
          fill: colors.choiceFill(selected),
          onPressed: saving
              ? null
              : () => setState(() {
                  name = key;
                  error = null;
                }),
          child: Padding(
            padding: const EdgeInsets.symmetric(vertical: 9),
            child: Column(
              spacing: 6,
              children: [
                _SkinFace(image, size: 44),
                Row(
                  mainAxisAlignment: MainAxisAlignment.center,
                  spacing: 4,
                  children: [
                    if (selected)
                      GlyphIcon(
                        Tabler.check,
                        size: 14,
                        color: colors.onPrimaryContainer,
                      ),
                    Flexible(
                      child: Text(
                        label,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: AppTextStyle.footnote
                            .of(context, emphasized: selected)
                            .copyWith(
                              color: selected
                                  ? colors.onPrimaryContainer
                                  : colors.onSurface,
                            ),
                      ),
                    ),
                  ],
                ),
              ],
            ),
          ),
        ),
      );
    }

    return PopScope<OfflineSkin>(
      canPop: !saving,
      child: Center(
        child: Padding(
          padding: const EdgeInsets.all(20),
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 414),
            child: Surface(
              color: colors.surfaceContainerLow,
              shape: AppShape.all(AppCorner.alert),
              clipBehavior: Clip.antiAlias,
              child: ExcludeFocus(
                excluding: saving,
                child: Padding(
                  padding: const EdgeInsets.all(18),
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    spacing: 12,
                    children: [
                      Text(
                        t.skins.skin,
                        style: AppTextStyle.title2.of(
                          context,
                          emphasized: true,
                        ),
                      ),
                      _SettingsGroup(
                        children: [
                          _SettingMenu<bool>(
                            title: t.skins.playerModel,
                            glyph: Tabler.user,
                            selected: slim,
                            enabled: !saving,
                            subtitle: _arms.firstMatch(models[slim]!)?.group(1),
                            choices: models,
                            onChanged: model,
                          ),
                        ],
                      ),
                      Flexible(
                        child: SingleChildScrollView(
                          child: Column(
                            spacing: 6,
                            children: [
                              SelectionSwitcher(
                                child: Column(
                                  key: ValueKey(slim),
                                  spacing: 6,
                                  children: [
                                    for (final row in presets)
                                      Row(
                                        spacing: 6,
                                        children: [
                                          for (final character in row)
                                            option(
                                              character.toLowerCase(),
                                              character,
                                              _builtin(character, slim),
                                            ),
                                        ],
                                      ),
                                  ],
                                ),
                              ),
                              Row(
                                spacing: 6,
                                children: [
                                  if (custom != null)
                                    option('', t.common.custom, custom!),
                                  Expanded(
                                    flex: 2,
                                    child: TextButton.icon(
                                      key: ValueKey(saving),
                                      onPressed: saving ? null : choose,
                                      icon: const LocalImageIcon(),
                                      label: Text(t.skins.choosePng),
                                    ),
                                  ),
                                ],
                              ),
                              if (error != null)
                                Semantics(
                                  liveRegion: true,
                                  child: Text(
                                    error!,
                                    style: TextStyle(color: colors.error),
                                  ),
                                ),
                            ],
                          ),
                        ),
                      ),
                      Row(
                        key: ValueKey(saving),
                        mainAxisAlignment: MainAxisAlignment.end,
                        spacing: 8,
                        children: [
                          TextButton(
                            onPressed: saving ? null : cancel,
                            child: Text(t.common.cancel),
                          ),
                          FilledButton(
                            onPressed: saving ? null : save,
                            child: Text(t.common.save),
                          ),
                        ],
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
