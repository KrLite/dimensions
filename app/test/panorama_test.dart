import 'package:dimensions/panorama.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('24 fps frame changes do not drift within a second', () {
    expect(panoramaFrameAt(41), 0);
    expect(panoramaFrameAt(42), 1);
    expect(panoramaFrameAt(999), 23);
    expect(panoramaFrameAt(1000), 24);
  });

  test('a six-minute rotation wraps to its starting orientation', () {
    expect(panoramaTurnsAt(panoramaFrameAt(90000)), .25);
    expect(panoramaTurnsAt(panoramaFrameAt(360000)), 0);
  });

  test('adjacent cube faces meet without reversing shared edges', () {
    final projection = PanoramaProjection();
    Offset project(int face, double u, double v) {
      projection.orient(face, .8, .6);
      return MatrixUtils.transformPoint(
        Matrix4.fromFloat64List(projection.matrix),
        Offset(u, v),
      );
    }

    // Off-center samples distinguish reversed edges from correctly joined ones.
    expect(project(0, 1, -.5), project(1, -1, -.5));
    expect(project(0, -1, .5), project(3, 1, .5));
    expect(project(1, 1, .5), project(2, -1, .5));
    expect(project(0, .5, -1), project(4, .5, 1));
    expect(project(0, .5, 1), project(5, .5, -1));
    expect(project(1, .5, -1), project(4, 1, -.5));
    expect(project(2, .5, -1), project(4, -.5, -1));
    expect(project(3, -.5, 1), project(5, -1, .5));
  });

  test('clipping culls the rear face and cuts the side at the near plane', () {
    final projection = PanoramaProjection()..orient(2, 1, 0);
    expect(projection.clip(), isNull);
    projection.orient(3, 1, 0);
    expect(projection.clip(), [.25, -1, 1, -1, 1, 1, .25, 1]);
  });
}
