import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/widgets.dart';

import 'src/rust/api.dart';

class Panorama extends StatefulWidget {
  const Panorama({
    super.key,
    required this.version,
    required this.preview,
    required this.fallback,
  });

  final String version;
  final bool preview;
  final Widget fallback;

  @override
  State<Panorama> createState() => _PanoramaState();
}

class _PanoramaState extends State<Panorama>
    with SingleTickerProviderStateMixin {
  late final AnimationController _pan;
  var _faces = <ui.ImageShader>[];
  _PanoramaPainter? _painter;
  bool _reduceMotion = false;

  @override
  void initState() {
    super.initState();
    assert(_testProjection());
    _pan = AnimationController(
      vsync: this,
      duration: const Duration(minutes: 4),
    );
    _load();
  }

  @override
  void didUpdateWidget(Panorama oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.version != widget.version ||
        oldWidget.preview != widget.preview) {
      _pan.stop();
      _releaseFaces();
      _faces = [];
      _load();
    }
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _reduceMotion = MediaQuery.maybeDisableAnimationsOf(context) ?? false;
    if (_reduceMotion) {
      _pan.stop();
    } else if (_painter != null && !_pan.isAnimating) {
      _pan.repeat();
    }
  }

  Future<void> _load() async {
    final faces = _faces;
    try {
      final paths = await panorama(
        version: widget.version,
        preview: widget.preview,
      );
      if (paths.length != 6) return;
      late final int edge;
      late final local = Matrix4.diagonal3Values(2 / edge, 2 / edge, 1)
        ..setTranslationRaw(-1, -1, 0);
      for (final path in paths) {
        if (!mounted || faces != _faces) return;
        final image = await _decode(path);
        try {
          if (!mounted || faces != _faces) return;
          if (faces.isEmpty) edge = image.width;
          if (image.width != edge || image.height != edge) {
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
          image.dispose();
        }
      }
    } catch (_) {
      // The bridge and the filesystem can both report missing artwork.
      if (mounted && faces == _faces) _releaseFaces();
      return;
    }
    setState(() => _painter = _PanoramaPainter(faces, _pan));
    if (!_reduceMotion) _pan.repeat();
  }

  Future<ui.Image> _decode(String path) async {
    final buffer = await ui.ImmutableBuffer.fromFilePath(path);
    final codec = await ui.instantiateImageCodecFromBuffer(buffer);
    try {
      return (await codec.getNextFrame()).image;
    } finally {
      codec.dispose();
    }
  }

  void _releaseFaces() {
    _painter = null;
    for (final face in _faces) {
      face.dispose();
    }
    _faces.clear();
  }

  @override
  void dispose() {
    _pan.dispose();
    _releaseFaces();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => _painter == null
      ? widget.fallback
      : CustomPaint(
          size: Size.infinite,
          painter: _painter,
          willChange: !_reduceMotion,
        );
}

class _PanoramaPainter extends CustomPainter {
  _PanoramaPainter(this.faces, this.pan) : super(repaint: pan);

  final List<ui.ImageShader> faces;
  final Animation<double> pan;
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
  projection.orient(2, 1, 0);
  assert(projection.clip() == null);
  projection.orient(3, 1, 0);
  final left = projection.clip()!;
  assert(left[0] == .25 && left[2] == 1 && left[6] == .25);
  return true;
}
