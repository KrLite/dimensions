import 'package:flutter/painting.dart';

import 'strings.dart';

enum Accent {
  purple(261),
  blue(219),
  teal(184),
  green(145),
  amber(40),
  coral(9),
  pink(329),
  custom(null);

  const Accent(this.hue);
  final int? hue;

  String get label => switch (this) {
    purple => t.preferences.accentPurple,
    blue => t.preferences.accentBlue,
    teal => t.preferences.accentTeal,
    green => t.preferences.accentGreen,
    amber => t.preferences.accentAmber,
    coral => t.preferences.accentCoral,
    pink => t.preferences.accentPink,
    custom => t.preferences.accentCustom,
  };
}

const dimensionsPurple = Color(0xff7c3cf4);

// Saturation and lightness knots, with extra control near bright yellows and
// cyan. The two ends match so wrapping around red produces no color seam.
const _knots = <(int, double, double)>[
  (0, .72, .479),
  (15, .80, .421),
  (30, .92, .342),
  (44, .97, .276),
  (60, .90, .232),
  (87, .76, .268),
  (115, .64, .297),
  (145, .75, .278),
  (172, .88, .255),
  (184, .90, .265),
  (205, .90, .380),
  (219, .87, .510),
  (240, .85, .642),
  (261, .8932, .5961),
  (280, .83, .520),
  (303, .70, .434),
  (329, .76, .455),
  (350, .75, .471),
  (360, .72, .479),
];

Color accentAt(int hue) {
  if (hue == Accent.purple.hue) return dimensionsPurple;
  final i = _knots.indexWhere((k) => k.$1 >= hue, 1);
  final (h0, s0, l0) = _knots[i - 1];
  final (h1, s1, l1) = _knots[i];
  final t = (hue - h0) / (h1 - h0);
  return HSLColor.fromAHSL(
    1,
    hue.toDouble(),
    s0 + (s1 - s0) * t,
    l0 + (l1 - l0) * t,
  ).toColor();
}
