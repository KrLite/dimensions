part of 'identity.dart';

class LocalImageIcon extends StatelessWidget {
  const LocalImageIcon({super.key, this.size = 18});
  final double size;

  @override
  Widget build(BuildContext context) =>
      FaIcon(FontAwesomeIcons.image, size: size);
}

class InstanceIcon extends StatelessWidget {
  const InstanceIcon(
    this.icon, {
    super.key,
    this.size = 34,
    this.preview = false,
  });
  final String icon;
  final double size;
  final bool preview;
  static final _pixelArt = t.instances.itemNames.keys.toSet();

  @override
  Widget build(BuildContext context) {
    if (icon.startsWith('custom:')) {
      return _StoredIcon(key: ValueKey((icon, preview)), icon: this);
    }
    return Image.asset(
      'assets/icons/$icon.png',
      width: size,
      height: size,
      fit: BoxFit.contain,
      excludeFromSemantics: true,
      filterQuality: _pixelArt.contains(icon)
          ? FilterQuality.none
          : FilterQuality.medium,
    );
  }
}

class _StoredIcon extends StatefulWidget {
  const _StoredIcon({super.key, required this.icon});
  final InstanceIcon icon;

  @override
  State<_StoredIcon> createState() => _StoredIconState();
}

class _StoredIconState extends State<_StoredIcon> {
  late final bytes = instanceIconBytes(
    preview: widget.icon.preview,
    icon: widget.icon.icon,
  );

  @override
  Widget build(BuildContext context) => SizedBox.square(
    dimension: widget.icon.size,
    child: FutureBuilder(
      future: bytes,
      builder: (context, snapshot) {
        if (snapshot.hasError) {
          return InstanceIcon('grass', size: widget.icon.size);
        }
        final data = snapshot.data;
        return data == null
            ? const SizedBox.shrink()
            : Image.memory(
                data,
                fit: BoxFit.contain,
                excludeFromSemantics: true,
              );
      },
    ),
  );
}

// Decode only the first frame and keep a small, self-contained PNG in the
// draft. Cancelling the wizard never writes a file or stores a source path.
Future<Uint8List> prepareInstanceIcon(XFile file) async {
  if (await file.length() > 16 * 1024 * 1024) throw const FormatException();
  final buffer = await ui.ImmutableBuffer.fromUint8List(
    await file.readAsBytes(),
  );
  ui.ImageDescriptor? image;
  ui.Codec? codec;
  ui.FrameInfo? frame;
  try {
    image = await ui.ImageDescriptor.encoded(buffer);
    final longest = image.width > image.height ? image.width : image.height;
    if (longest > 4096) throw const FormatException();
    final ratio = longest > 256 ? 256 / longest : 1.0;
    codec = await image.instantiateCodec(
      targetWidth: (image.width * ratio).round().clamp(1, 256),
      targetHeight: (image.height * ratio).round().clamp(1, 256),
    );
    frame = await codec.getNextFrame();
    final data = await frame.image.toByteData(format: ui.ImageByteFormat.png);
    if (data == null) throw const FormatException();
    return Uint8List.sublistView(data);
  } finally {
    frame?.image.dispose();
    codec?.dispose();
    image?.dispose();
    buffer.dispose();
  }
}

enum _Category { blocks, items, animals }

class _IconPicker extends StatefulWidget {
  const _IconPicker({
    required this.draft,
    required this.height,
    required this.onChanged,
  });
  final double height;
  final InstanceDraft draft;
  final VoidCallback onChanged;

  @override
  State<_IconPicker> createState() => _IconPickerState();
}

class _IconPickerState extends State<_IconPicker> {
  late var category = t.instances.itemNames.containsKey(widget.draft.preset)
      ? _Category.items
      : t.instances.animalNames.containsKey(widget.draft.preset)
      ? _Category.animals
      : _Category.blocks;
  bool picking = false;
  int revision = 0;
  String? error;

  void select(String? id) {
    revision++;
    widget.draft.preset = id;
    error = null;
    widget.onChanged();
  }

  Future<void> upload() async {
    if (picking) return;
    final ticket = revision;
    setState(() => picking = true);
    try {
      final file = await openFile(
        acceptedTypeGroups: const [
          XTypeGroup(
            label: 'PNG, JPEG, WebP',
            extensions: ['png', 'jpg', 'jpeg', 'webp'],
          ),
        ],
      );
      if (!mounted || file == null) return;
      final png = await prepareInstanceIcon(file);
      if (!mounted || ticket != revision) return;
      widget.draft.upload = png;
      select(null);
    } on PlatformException {
      error = t.modpacks.filePickerFailed;
    } on FileSystemException {
      error = t.modpacks.filePickerFailed;
    } on Exception {
      // ImageDescriptor and Codec report malformed images as plain Exceptions.
      error = t.instances.invalidIcon;
    } finally {
      if (mounted) setState(() => picking = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final draft = widget.draft;
    final labels = t.instances;
    final choices = switch (category) {
      _Category.blocks => labels.blockNames,
      _Category.items => labels.itemNames,
      _Category.animals => labels.animalNames,
    };
    final entries = choices.entries.toList(growable: false);
    final colors = context.colorScheme;
    Widget tile(String? id, String name, Widget artwork) => Tooltip(
      message: name,
      child: Semantics(
        label: name,
        child: ChoiceSurface(
          selected: draft.preset == id,
          shape: AppShape.all(12),
          fill: colors.choiceFill(draft.preset == id),
          onPressed: () => select(id),
          child: Center(child: artwork),
        ),
      ),
    );
    return Column(
      spacing: 6,
      children: [
        Row(
          spacing: 8,
          children: [
            Expanded(
              child: Padding(
                padding: const EdgeInsets.symmetric(vertical: 4),
                child: ConnectedButtonGroup(
                  children: [
                    for (final (value, label) in [
                      (_Category.blocks, labels.blocks),
                      (_Category.items, labels.items),
                      (_Category.animals, labels.animals),
                    ])
                      Expanded(
                        child: ConnectedButton(
                          first: value == _Category.blocks,
                          last: value == _Category.animals,
                          selected: category == value,
                          semanticLabel: label,
                          background: colors.choiceFill(false, solid: true),
                          outer: 18,
                          inner: 5,
                          onTap: () => setState(() => category = value),
                          builder: (color) => SizedBox(
                            height: 36,
                            child: Center(
                              child: Text(
                                label,
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: context.listSubtitleStyle.copyWith(
                                  color: color,
                                ),
                              ),
                            ),
                          ),
                        ),
                      ),
                  ],
                ),
              ),
            ),
            if (draft.upload case final image?)
              SizedBox.square(
                dimension: 40,
                child: tile(
                  null,
                  t.common.custom,
                  Image.memory(image, width: 30, height: 30),
                ),
              ),
            IconButton(
              key: ValueKey(picking),
              tooltip: labels.importIcon,
              icon: const LocalImageIcon(size: 17),
              onPressed: picking ? null : upload,
            ),
          ],
        ),
        if (error case final message?)
          Semantics(
            liveRegion: true,
            child: Text(message, style: TextStyle(color: colors.error)),
          ),
        SizedBox(
          height: widget.height,
          child: FadedScroll(
            child: AnimatedSwitcher(
              duration: context.motionDuration(
                const Duration(milliseconds: 160),
              ),
              child: LayoutBuilder(
                key: ValueKey(category),
                builder: (context, box) => GridView.builder(
                  primary: false,
                  padding: const EdgeInsets.symmetric(vertical: 10),
                  gridDelegate: SliverGridDelegateWithFixedCrossAxisCount(
                    crossAxisCount: (box.maxWidth / 58).floor().clamp(1, 8),
                    mainAxisExtent: 50,
                    crossAxisSpacing: 6,
                    mainAxisSpacing: 6,
                  ),
                  itemCount: entries.length,
                  itemBuilder: (context, index) {
                    final entry = entries[index];
                    return tile(
                      entry.key,
                      entry.value,
                      InstanceIcon(entry.key, size: 36),
                    );
                  },
                ),
              ),
            ),
          ),
        ),
      ],
    );
  }
}
