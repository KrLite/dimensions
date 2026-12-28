import 'dart:io';

import 'package:dimensions/main.dart' show photoMotion, photoName, photoStep;
import 'package:flutter/animation.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('returning home fades without scaling the photo', () {
    const halfway = AlwaysStoppedAnimation<double>(0.5);
    final home = photoMotion(halfway, toHome: true);
    expect(home.opacity.value, inExclusiveRange(0, 1));
    expect(home.scale.value, 1);
    expect(photoMotion(halfway, toHome: false).scale.value, lessThan(1));
    expect(
      photoMotion(kAlwaysDismissedAnimation, toHome: true).opacity.value,
      0,
    );
  });

  test('navigation stops at either end, including a single photo', () {
    expect(photoStep(0, -1, 1), isNull);
    expect(photoStep(0, 1, 1), isNull);
    expect(photoStep(1, 1, 3), 2);
    expect(photoStep(2, 1, 3), isNull);
    expect(photoStep(1, -1, 3), 0);
    expect(photoStep(0, -1, 3), isNull);
  });

  test('photo labels preserve the filename without the directory', () {
    expect(
      photoName('screenshots${Platform.pathSeparator}山谷 (2).png'),
      '山谷 (2).png',
    );
  });
}
