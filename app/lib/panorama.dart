import 'dart:async';
import 'dart:io';
import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart' show ValueListenable;
import 'package:flutter/widgets.dart';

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

int _frameAt(int ms) => ms * _fps ~/ Duration.millisecondsPerSecond;

double _turnsAt(int frame) => frame % _framesPerTurn / _framesPerTurn;

class _PanoramaState extends State<Panorama> {
  static final _blur = ui.ImageFilter.blur(
    sigmaX: 1.8,
    sigmaY: 1.8,
    tileMode: TileMode.clamp,
  );
  final _pan = ValueNotifier<double>(0);
  final _clock = Stopwatch();
  late final AppLifecycleListener _lifecycle;
  Timer? _frame, _dwell;
  List<ui.ImageShader>? _faces;
  _PanoramaPainter? _painter;
  bool _visible = false, _reduceMotion = false;

  @override
  void initState() {
    super.initState();
    assert(_testProjection());
    _lifecycle = AppLifecycleListener(onStateChange: (_) => _sync());
  }

  @override
  void didUpdateWidget(Panorama oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.version != widget.version ||
        oldWidget.preview != widget.preview) {
      _dwell?.cancel();
      _dwell = null;
      _releaseFaces();
      _faces = null;
    }
    _sync();
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _visible =
        TickerMode.valuesOf(context).enabled &&
        (ModalRoute.isCurrentOf(context) ?? true);
    _reduceMotion = MediaQuery.maybeDisableAnimationsOf(context) ?? false;
    _sync();
  }

  void _sync() {
    final state = WidgetsBinding.instance.lifecycleState;
    final active =
        _visible && (state == null || state == AppLifecycleState.resumed);
    final load = active && _faces == null;
    if (load &&
        widget.transient &&
        _source(widget.version, widget.preview).files == null) {
      // Scrubbing past a card must not start a jar download.
      _dwell ??= Timer(const Duration(milliseconds: 450), _load);
    } else {
      _dwell?.cancel();
      _dwell = null;
      if (load) _load();
    }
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
    final frame = _frameAt(ms);
    _pan.value = _turnsAt(frame);
    final next = ((frame + 1) * Duration.millisecondsPerSecond / _fps).ceil();
    _frame = Timer(Duration(milliseconds: next - ms), _tick);
  }

  Future<void> _load() async {
    final faces = _faces = <ui.ImageShader>[];
    final source = _source(widget.version, widget.preview);
    final request = source.files ??= source.open(
      widget.version,
      widget.preview,
    );
    final files = await request;
    if (files == null) {
      if (source.files == request) source.files = null;
      return;
    }
    late final int edge;
    late final local = Matrix4.diagonal3Values(2 / edge, 2 / edge, 1)
      ..setTranslationRaw(-1, -1, 0);
    for (final file in files) {
      // List identity also rejects an old completion after A → B → A.
      if (!mounted || faces != _faces) return;
      final info = await _firstFrame(file);
      try {
        if (!mounted || faces != _faces) return;
        final image = info?.image;
        if (image != null && faces.isEmpty) edge = image.width;
        if (image == null || image.width != edge || image.height != edge) {
          source.files = null;
          source.thumbnail.value = null;
          _releaseFaces();
          return;
        }
        faces.add(
          ui.ImageShader(
            image,
            TileMode.clamp,
            TileMode.clamp,
            local.storage,
            filterQuality: FilterQuality.low,
          ),
        );
      } finally {
        info?.dispose();
      }
    }
    // The initial view looks closest to the center of the second face.
    source.thumbnail.value = files[1];
    setState(() => _painter = _PanoramaPainter(faces, _pan));
    _sync();
  }

  Future<ImageInfo?> _firstFrame(FileImage file) {
    final stream = file.resolve(ImageConfiguration.empty);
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
    _painter = null;
    final faces = _faces;
    if (faces == null) return;
    for (final face in faces) {
      face.dispose();
    }
    faces.clear();
  }

  @override
  void dispose() {
    _lifecycle.dispose();
    _dwell?.cancel();
    _frame?.cancel();
    _pan.dispose();
    _releaseFaces();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => CustomPaint(
    foregroundPainter: _Shade(widget.raised),
    child: _painter == null
        ? widget.fallback
        : ClipRect(
            child: ImageFiltered(
              imageFilter: _blur,
              child: CustomPaint(
                size: Size.infinite,
                painter: _painter,
                willChange: !_reduceMotion,
              ),
            ),
          ),
  );
}

class _Shade extends CustomPainter {
  const _Shade(this.raised);
  final bool raised;

  // Bake one narrow strip per layout. The dither stays still over the moving
  // view, and the repeated shader draws the entire gradient in one pass.
  static const _height = 384;
  static final _normal = _strip(false);
  static final _high = _strip(true);

  static Paint _strip(bool raised) {
    const bayer = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
    final recorder = ui.PictureRecorder();
    final canvas = Canvas(recorder);
    final paint = Paint()..isAntiAlias = false;
    final clear = raised ? .10 : .24;
    final text = raised ? .32 : .55;
    for (var y = 0; y < _height; y++) {
      final t = (y + .5) / _height;
      final opacity = t < clear
          ? .38 * (1 - t / clear)
          : t < text
          ? .64 * (t - clear) / (text - clear)
          : .64 + .23 * (t - text) / (1 - text);
      for (var x = 0; x < 4; x++) {
        final threshold = bayer[(y % 4) * 4 + x];
        final alpha = ((opacity * 255 + threshold + .5) ~/ 16) * 16;
        canvas.drawRect(
          Rect.fromLTWH(x.toDouble(), y.toDouble(), 1, 1),
          paint..color = Color.fromARGB(alpha, 7, 10, 23),
        );
      }
    }
    final picture = recorder.endRecording();
    final strip = picture.toImageSync(4, _height);
    picture.dispose();
    paint.shader = ui.ImageShader(
      strip,
      TileMode.repeated,
      TileMode.clamp,
      Matrix4.identity().storage,
      filterQuality: FilterQuality.none,
    );
    strip.dispose();
    return paint..color = const Color(0xffffffff);
  }

  @override
  void paint(Canvas canvas, Size size) {
    if (size.isEmpty) return;
    final scale = size.height / _height;
    canvas.save();
    canvas.scale(scale);
    canvas.drawRect(
      Rect.fromLTWH(0, 0, size.width / scale, _height.toDouble()),
      raised ? _high : _normal,
    );
    canvas.restore();
  }

  @override
  bool shouldRepaint(_Shade oldDelegate) => raised != oldDelegate.raised;
}

class _PanoramaPainter extends CustomPainter {
  _PanoramaPainter(this.faces, this.pan) : super(repaint: pan);

  final List<ui.ImageShader> faces;
  final ValueListenable<double> pan;
  final _projection = _Projection();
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

class _Projection {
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

bool _testProjection() {
  assert(_frameAt(41) == 0 && _frameAt(42) == 1);
  assert(_frameAt(999) == 23 && _frameAt(1000) == 24);
  assert(_turnsAt(_frameAt(90000)) == .25);
  assert(_turnsAt(_frameAt(_turn.inMilliseconds)) == 0);
  final projection = _Projection();
  Offset project(int face, double u, double v) {
    projection.orient(face, .8, .6);
    return MatrixUtils.transformPoint(
      Matrix4.fromFloat64List(projection.matrix),
      Offset(u, v),
    );
  }

  // Off-center samples distinguish reversed edges from correctly joined ones.
  assert(project(0, 1, -.5) == project(1, -1, -.5));
  assert(project(0, -1, .5) == project(3, 1, .5));
  assert(project(1, 1, .5) == project(2, -1, .5));
  assert(project(0, .5, -1) == project(4, .5, 1));
  assert(project(0, .5, 1) == project(5, .5, -1));
  assert(project(1, .5, -1) == project(4, 1, -.5));
  assert(project(2, .5, -1) == project(4, -.5, -1));
  assert(project(3, -.5, 1) == project(5, -1, .5));
  projection.orient(2, 1, 0);
  assert(projection.clip() == null);
  projection.orient(3, 1, 0);
  final left = projection.clip()!;
  assert(left[0] == .25 && left[2] == 1 && left[6] == .25);
  return true;
}
