import 'dart:async';
import 'dart:io';
import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart' show ValueListenable;
import 'package:flutter/widgets.dart';

import 'motion.dart';
import 'src/rust/api.dart';

// Only the large view may acquire a client. Share its in-flight request and
// file providers; Flutter's image cache owns the decoded pixels, not this map.
final _sources = <(String, bool), _Source>{};

_Source _source(String version, bool preview) =>
    _sources.putIfAbsent((version, preview), _Source.new);

class _Source {
  final thumbnail = ValueNotifier<FileImage?>(null);
  Future<List<FileImage>?>? files;

  Future<List<FileImage>?> open(String version, bool preview) async {
    final List<String> paths;
    try {
      paths = await panorama(version: version, preview: preview);
    } on String {
      // The bridge returns a string error for unavailable artwork.
      return null;
    } on StateError {
      // The native bridge is not initialized in standalone widget previews.
      return null;
    }
    if (paths.length != 6) return null;
    return [for (final path in paths) FileImage(File(path))];
  }
}

class Panorama extends StatefulWidget {
  const Panorama({
    super.key,
    required this.version,
    required this.preview,
    required this.fallback,
    this.transient = false,
    this.raised = false,
  });

  final String version;
  final bool preview;
  final Widget fallback;
  final bool transient;
  final bool raised;

  static ValueListenable<FileImage?> thumbnail(
    String version, {
    required bool preview,
  }) => _source(version, preview).thumbnail;

  @override
  State<Panorama> createState() => _PanoramaState();
}

const _fps = 24;
const _turn = Duration(minutes: 6);
final _framesPerTurn = _fps * _turn.inSeconds;

int panoramaFrameAt(int ms) => ms * _fps ~/ Duration.millisecondsPerSecond;

double panoramaTurnsAt(int frame) => frame % _framesPerTurn / _framesPerTurn;

class _PanoramaState extends State<Panorama> {
  final _pan = ValueNotifier<double>(0);
  final _clock = Stopwatch();
  late final AppLifecycleListener _lifecycle;
  Timer? _frame, _dwell;
  Object? _loading;
  _PanoramaPainter? _painter;
  bool _visible = false, _active = false, _reduceMotion = false;

  @override
  void initState() {
    super.initState();
    _lifecycle = AppLifecycleListener(
      onStateChange: (state) =>
          _sync(retry: state == AppLifecycleState.resumed),
    );
  }

  @override
  void didUpdateWidget(Panorama oldWidget) {
    super.didUpdateWidget(oldWidget);
    final changed =
        oldWidget.version != widget.version ||
        oldWidget.preview != widget.preview;
    if (changed) _releaseFaces();
    _sync(retry: changed || (oldWidget.transient && !widget.transient));
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _visible = TickerMode.valuesOf(context).enabled;
    _reduceMotion =
        Motion.fadesOnly(context) ||
        (MediaQuery.maybeDisableAnimationsOf(context) ?? false);
    _sync();
  }

  void _sync({bool retry = false}) {
    final state = WidgetsBinding.instance.lifecycleState;
    // On desktop an inactive window can still be fully visible.
    final active =
        _visible &&
        (state == null ||
            state == AppLifecycleState.resumed ||
            state == AppLifecycleState.inactive);
    // Rebuilds alone must not keep retrying unavailable artwork.
    if (!active) {
      _cancelDwell();
    } else if ((!_active || retry) && _loading == null && _painter == null) {
      if (widget.transient &&
          _source(widget.version, widget.preview).files == null) {
        // Scrubbing past a card must not start a jar download.
        _dwell ??= Timer(const Duration(milliseconds: 450), _load);
      } else {
        _load();
      }
    }
    _active = active;
    if (active && !_reduceMotion && _painter != null) {
      if (_frame == null) {
        _clock.start();
        _tick();
      }
    } else {
      _frame?.cancel();
      _frame = null;
      _clock.stop();
    }
  }

  // Schedule only the next paint, not a ticker at the display refresh rate.
  // Absolute deadlines skip missed frames without drifting or counting pauses.
  void _tick() {
    final ms = _clock.elapsedMilliseconds;
    final frame = panoramaFrameAt(ms);
    _pan.value = panoramaTurnsAt(frame);
    final next = ((frame + 1) * Duration.millisecondsPerSecond / _fps).ceil();
    _frame = Timer(Duration(milliseconds: next - ms), _tick);
  }

  void _cancelDwell() {
    _dwell?.cancel();
    _dwell = null;
  }

  Future<void> _load() async {
    _cancelDwell();
    final ticket = _loading = Object();
    final source = _source(widget.version, widget.preview);
    final request = source.files ??= source.open(
      widget.version,
      widget.preview,
    );
    List<ImageInfo?>? frames;
    try {
      final files = await request;
      if (files == null) {
        if (source.files == request) source.files = null;
        return;
      }
      // A → B → A can reuse the same source request, but not the same view.
      if (_loading != ticket) return;
      frames = await Future.wait(files.map(_firstFrame));
      if (_loading != ticket || source.files != request) return;
      final edge = frames.first?.image.width;
      if (edge == null ||
          frames.any(
            (f) => f == null || f.image.width != edge || f.image.height != edge,
          )) {
        source.files = null;
        source.thumbnail.value = null;
        return;
      }
      final local = Matrix4.diagonal3Values(2 / edge, 2 / edge, 1)
        ..setTranslationRaw(-1, -1, 0);
      final faces = <ui.ImageShader>[];
      for (final frame in frames) {
        faces.add(
          ui.ImageShader(
            frame!.image,
            TileMode.clamp,
            TileMode.clamp,
            local.storage,
            filterQuality: FilterQuality.low,
          ),
        );
      }
      // The initial view looks closest to the center of the second face.
      source.thumbnail.value = files[1];
      setState(() => _painter = _PanoramaPainter(faces, _pan));
      _sync();
    } finally {
      if (_loading == ticket) _loading = null;
      if (frames != null) {
        for (final frame in frames) {
          frame?.dispose();
        }
      }
    }
  }

  Future<ImageInfo?> _firstFrame(FileImage file) {
    // Soften the scene once at decode instead of blurring every frame.
    final stream = ResizeImage(
      file,
      width: 512,
      allowUpscaling: false,
    ).resolve(ImageConfiguration.empty);
    final result = Completer<ImageInfo?>();
    late final ImageStreamListener listener;
    void finish(ImageInfo? info) {
      stream.removeListener(listener);
      result.complete(info);
    }

    listener = ImageStreamListener(
      (info, _) => finish(info),
      onError: (_, _) => finish(null),
      reportErrors: false,
    );
    stream.addListener(listener);
    return result.future;
  }

  void _releaseFaces() {
    _cancelDwell();
    _loading = null;
    final faces = _painter?.faces;
    _painter = null;
    if (faces == null) return;
    for (final face in faces) {
      face.dispose();
    }
    faces.clear();
  }

  @override
  void dispose() {
    _lifecycle.dispose();
    _frame?.cancel();
    _pan.dispose();
    _releaseFaces();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => DecoratedBox(
    position: DecorationPosition.foreground,
    decoration: BoxDecoration(
      gradient: LinearGradient(
        begin: Alignment.topCenter,
        end: Alignment.bottomCenter,
        colors: const [
          Color(0x500c1020),
          Color(0x000c1020),
          Color(0x990b1020),
          Color(0xcc070a17),
        ],
        stops: widget.raised ? const [0, .10, .32, 1] : const [0, .24, .55, 1],
      ),
    ),
    child: _painter == null
        ? widget.fallback
        : ClipRect(
            child: CustomPaint(
              size: Size.infinite,
              painter: _painter,
              willChange: !_reduceMotion,
            ),
          ),
  );
}

class _PanoramaPainter extends CustomPainter {
  _PanoramaPainter(this.faces, this.pan) : super(repaint: pan);

  final List<ui.ImageShader> faces;
  final ValueListenable<double> pan;
  final _projection = PanoramaProjection();
  final _paint = Paint()..isAntiAlias = false;

  @override
  void paint(Canvas canvas, Size size) {
    if (size.isEmpty) return;
    final yaw = (pan.value + .2) * 2 * math.pi;
    final c = math.cos(yaw), s = math.sin(yaw);
    final focal = math.max(size.height * .664, size.width * .3);
    canvas.save();
    canvas.clipRect(Offset.zero & size);
    canvas.translate(size.width / 2, size.height / 2);
    canvas.scale(focal);
    for (var face = 0; face < faces.length; face++) {
      _projection.orient(face, c, s);
      final points = _projection.clip();
      if (points == null) continue;
      final vertices = ui.Vertices.raw(
        ui.VertexMode.triangleFan,
        points,
        textureCoordinates: points,
      );
      canvas.save();
      canvas.transform(_projection.matrix);
      canvas.drawVertices(
        vertices,
        BlendMode.src,
        _paint..shader = faces[face],
      );
      canvas.restore();
      vertices.dispose();
    }
    canvas.restore();
  }

  @override
  bool shouldRepaint(_PanoramaPainter oldDelegate) =>
      faces != oldDelegate.faces || pan != oldDelegate.pan;
}

class PanoramaProjection {
  final matrix = Matrix4.identity().storage;
  final _points = Float32List(10);

  // Local face coordinates run from -1 to 1, with y down. Keep camera depth
  // in homogeneous w so the rasterizer interpolates the texture in perspective.
  void orient(int face, double c, double s) {
    if (face < 4) {
      final (right, depth) = switch (face) {
        0 => (c, s),
        1 => (s, -c),
        2 => (-c, -s),
        _ => (-s, c),
      };
      matrix[0] = matrix[15] = right;
      matrix[3] = depth;
      matrix[12] = -depth;
      matrix[5] = 1;
      matrix[4] = matrix[7] = matrix[13] = 0;
    } else {
      final sign = face == 4 ? 1.0 : -1.0;
      matrix[0] = c;
      matrix[3] = s;
      matrix[4] = -sign * s;
      matrix[7] = sign * c;
      matrix[13] = -sign;
      matrix[5] = matrix[12] = matrix[15] = 0;
    }
  }

  // Clip before the perspective divide. At the capped field of view even the
  // corner rays leave the cube at depth > .4. A cut square has at most 5 points.
  Float32List? clip() {
    const near = .25;
    const corners = [-1.0, -1.0, 1.0, -1.0, 1.0, 1.0, -1.0, 1.0];
    var x = -1.0, y = 1.0;
    var z = matrix[3] * x + matrix[7] * y + matrix[15];
    var count = 0;
    for (var i = 0; i < corners.length; i += 2) {
      final u = corners[i], v = corners[i + 1];
      final w = matrix[3] * u + matrix[7] * v + matrix[15];
      if ((z < near) != (w < near)) {
        final t = (near - z) / (w - z);
        _points[count++] = x + (u - x) * t;
        _points[count++] = y + (v - y) * t;
      }
      if (w >= near) {
        _points[count++] = u;
        _points[count++] = v;
      }
      x = u;
      y = v;
      z = w;
    }
    return count < 6 ? null : Float32List.sublistView(_points, 0, count);
  }
}
