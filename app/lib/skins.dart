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
  late String name = widget.initial.name;
  late bool slim = name.isEmpty ? widget.initial.slim : _slimPreset(name);
  final lastChoice = {false: 'steve', true: 'alex'};

  void model(bool next) {
    if (slim == next) return;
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
    if (file == null || !mounted) return;
    final invalid = tr(
      'Choose a 64×64 or 64×32 PNG up to 1 MB.',
      '请选择 1 MB 以内的 64×64 或 64×32 PNG。',
    );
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
      final image = MemoryImage(bytes);
      if (!mounted) return;
      var valid = true;
      await precacheImage(image, context, onError: (_, _) => valid = false);
      if (!mounted) return;
      if (!valid) throw const FormatException();
      setState(() {
        custom = image;
        upload = file.path;
        name = '';
        error = null;
      });
    } on FormatException {
      if (mounted) setState(() => error = invalid);
    } on FileSystemException catch (e) {
      if (mounted) setState(() => error = _message(e));
    }
  }

  Future<void> save() async {
    if (saving) return;
    setState(() {
      saving = true;
      error = null;
    });
    try {
      final next = await setOfflineSkin(
        preview: _preview,
        id: widget.id,
        name: name,
        slim: slim,
        path: name.isEmpty ? upload : null,
      );
      if (next.path != null && upload != null) {
        await _skinProvider(next).evict();
      }
      if (mounted) Navigator.pop(context, next);
    } on AnyhowException catch (e) {
      if (mounted) {
        setState(() {
          saving = false;
          error = _message(e);
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final colors = context.colorScheme;
    final presets = slim ? _slimSkins : _wideSkins;
    Widget option(String key, String label, ImageProvider image) {
      final selected = name == key;
      return Expanded(
        child: ChoiceSurface(
          selected: selected,
          shape: AppShape.all(14),
          fill: selected ? colors.primaryContainer : colors.surfaceContainerLow,
          onPressed: () => setState(() {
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
                        Glyphs.check,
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

    return Center(
      child: Padding(
        padding: const EdgeInsets.all(20),
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 414),
          child: Surface(
            color: SurfaceLevel.card.colorOf(colors),
            shape: AppShape.all(AppCorner.alert),
            clipBehavior: Clip.antiAlias,
            child: AbsorbPointer(
              absorbing: saving,
              child: Padding(
                padding: const EdgeInsets.all(18),
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  spacing: 12,
                  children: [
                    Text(
                      tr('Skin', '皮肤'),
                      style: AppTextStyle.title2.of(context, emphasized: true),
                    ),
                    ConnectedButtonGroup(
                      children: [
                        for (final (value, label) in [
                          (false, tr('Steve (wide)', 'Steve 标准手臂')),
                          (true, tr('Alex (slim)', 'Alex 细手臂')),
                        ])
                          Expanded(
                            child: ConnectedButton(
                              first: !value,
                              last: value,
                              selected: slim == value,
                              outer: 19,
                              inner: 6,
                              background: colors.secondaryContainer,
                              semanticLabel: label,
                              onTap: () => model(value),
                              builder: (color) => SizedBox(
                                height: 38,
                                child: Center(
                                  child: Text(
                                    label,
                                    style: AppTextStyle.subheadline
                                        .of(context, emphasized: true)
                                        .copyWith(color: color),
                                  ),
                                ),
                              ),
                            ),
                          ),
                      ],
                    ),
                    Flexible(
                      child: SingleChildScrollView(
                        child: Column(
                          spacing: 6,
                          children: [
                            AnimatedSwitcher(
                              duration: context.motionDuration(
                                const Duration(milliseconds: 175),
                              ),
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
                                  option('', tr('Custom', '自定义'), custom!),
                                Expanded(
                                  flex: 2,
                                  child: TextButton(
                                    onPressed: choose,
                                    child: Text(tr('Choose PNG…', '选取 PNG…')),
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
                      mainAxisAlignment: MainAxisAlignment.end,
                      spacing: 8,
                      children: [
                        TextButton(
                          onPressed: () => Navigator.pop(context),
                          child: Text(tr('Cancel', '取消')),
                        ),
                        FilledButton(
                          onPressed: save,
                          child: Text(tr('Save', '保存')),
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
    );
  }
}
