// Tabler Icons 3.64.0 (https://tabler.io/icons). Original 24-unit SVG paths,
// rendered by Prism so menu items and standalone buttons share one stroke.
// MIT License
//
// Copyright (c) 2020-2026 Paweł Kuna
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

import 'package:prism_ui/icons/icons.dart';

abstract final class Tabler {
  static const activity = Glyph([
    GlyphPath('M3 12h4l3 8l4 -16l3 8h4', role: GlyphRole.line),
  ]);

  static const adjustments = Glyph([
    GlyphPath('M4 10a2 2 0 1 0 4 0a2 2 0 0 0 -4 0', role: GlyphRole.line),
    GlyphPath('M6 4v4', role: GlyphRole.line),
    GlyphPath('M6 12v8', role: GlyphRole.line),
    GlyphPath('M10 16a2 2 0 1 0 4 0a2 2 0 0 0 -4 0', role: GlyphRole.line),
    GlyphPath('M12 4v10', role: GlyphRole.line),
    GlyphPath('M12 18v2', role: GlyphRole.line),
    GlyphPath('M16 7a2 2 0 1 0 4 0a2 2 0 0 0 -4 0', role: GlyphRole.line),
    GlyphPath('M18 4v1', role: GlyphRole.line),
    GlyphPath('M18 9v11', role: GlyphRole.line),
  ]);

  static const alertCircle = Glyph([
    GlyphPath('M3 12a9 9 0 1 0 18 0a9 9 0 0 0 -18 0', role: GlyphRole.line),
    GlyphPath('M12 8v4', role: GlyphRole.line),
    GlyphPath('M12 16h.01', role: GlyphRole.line),
  ]);

  static const appWindow = Glyph([
    GlyphPath(
      'M3 7a2 2 0 0 1 2 -2h14a2 2 0 0 1 2 2v10a2 2 0 0 1 -2 2h-14a2 2 0 0 1 -2 -2v-10',
      role: GlyphRole.line,
    ),
    GlyphPath('M6 8h.01', role: GlyphRole.line),
    GlyphPath('M9 8h.01', role: GlyphRole.line),
  ]);

  static const archive = Glyph([
    GlyphPath(
      'M3 6a2 2 0 0 1 2 -2h14a2 2 0 0 1 2 2a2 2 0 0 1 -2 2h-14a2 2 0 0 1 -2 -2',
      role: GlyphRole.line,
    ),
    GlyphPath(
      'M5 8v10a2 2 0 0 0 2 2h10a2 2 0 0 0 2 -2v-10',
      role: GlyphRole.line,
    ),
    GlyphPath('M10 12l4 0', role: GlyphRole.line),
  ]);

  static const arrowBarToRight = Glyph([
    GlyphPath('M14 12l-10 0', role: GlyphRole.line),
    GlyphPath('M14 12l-4 4', role: GlyphRole.line),
    GlyphPath('M14 12l-4 -4', role: GlyphRole.line),
    GlyphPath('M20 4l0 16', role: GlyphRole.line),
  ], matchTextDirection: true);

  static const arrowLeft = Glyph([
    GlyphPath('M5 12l14 0', role: GlyphRole.line),
    GlyphPath('M5 12l6 6', role: GlyphRole.line),
    GlyphPath('M5 12l6 -6', role: GlyphRole.line),
  ], matchTextDirection: true);

  static const arrowsSort = Glyph([
    GlyphPath('M3 9l4 -4l4 4m-4 -4v14', role: GlyphRole.line),
    GlyphPath('M21 15l-4 4l-4 -4m4 4v-14', role: GlyphRole.line),
  ]);

  static const book = Glyph([
    GlyphPath('M3 19a9 9 0 0 1 9 0a9 9 0 0 1 9 0', role: GlyphRole.line),
    GlyphPath('M3 6a9 9 0 0 1 9 0a9 9 0 0 1 9 0', role: GlyphRole.line),
    GlyphPath('M3 6l0 13', role: GlyphRole.line),
    GlyphPath('M12 6l0 13', role: GlyphRole.line),
    GlyphPath('M21 6l0 13', role: GlyphRole.line),
  ]);

  static const box = Glyph([
    GlyphPath(
      'M12 3l8 4.5l0 9l-8 4.5l-8 -4.5l0 -9l8 -4.5',
      role: GlyphRole.line,
    ),
    GlyphPath('M12 12l8 -4.5', role: GlyphRole.line),
    GlyphPath('M12 12l0 9', role: GlyphRole.line),
    GlyphPath('M12 12l-8 -4.5', role: GlyphRole.line),
  ]);

  static const brandDiscord = Glyph([
    GlyphPath('M8 12a1 1 0 1 0 2 0a1 1 0 0 0 -2 0', role: GlyphRole.line),
    GlyphPath('M14 12a1 1 0 1 0 2 0a1 1 0 0 0 -2 0', role: GlyphRole.line),
    GlyphPath(
      'M15.5 17c0 1 1.5 3 2 3c1.5 0 2.833 -1.667 3.5 -3c.667 -1.667 .5 -5.833 -1.5 -11.5c-1.457 -1.015 -3 -1.34 -4.5 -1.5l-.972 1.923a11.913 11.913 0 0 0 -4.053 0l-.975 -1.923c-1.5 .16 -3.043 .485 -4.5 1.5c-2 5.667 -2.167 9.833 -1.5 11.5c.667 1.333 2 3 3.5 3c.5 0 2 -2 2 -3',
      role: GlyphRole.line,
    ),
    GlyphPath('M7 16.5c3.5 1 6.5 1 10 0', role: GlyphRole.line),
  ]);

  static const brandGithub = Glyph([
    GlyphPath(
      'M9 19c-4.3 1.4 -4.3 -2.5 -6 -3m12 5v-3.5c0 -1 .1 -1.4 -.5 -2c2.8 -.3 5.5 -1.4 5.5 -6a4.6 4.6 0 0 0 -1.3 -3.2a4.2 4.2 0 0 0 -.1 -3.2s-1.1 -.3 -3.5 1.3a12.3 12.3 0 0 0 -6.2 0c-2.4 -1.6 -3.5 -1.3 -3.5 -1.3a4.2 4.2 0 0 0 -.1 3.2a4.6 4.6 0 0 0 -1.3 3.2c0 4.6 2.7 5.7 5.5 6c-.6 .6 -.6 1.2 -.5 2v3.5',
      role: GlyphRole.line,
    ),
  ]);

  static const bug = Glyph([
    GlyphPath('M9 9v-1a3 3 0 0 1 6 0v1', role: GlyphRole.line),
    GlyphPath(
      'M8 9h8a6 6 0 0 1 1 3v3a5 5 0 0 1 -10 0v-3a6 6 0 0 1 1 -3',
      role: GlyphRole.line,
    ),
    GlyphPath('M3 13l4 0', role: GlyphRole.line),
    GlyphPath('M17 13l4 0', role: GlyphRole.line),
    GlyphPath('M12 20l0 -6', role: GlyphRole.line),
    GlyphPath('M4 19l3.35 -2', role: GlyphRole.line),
    GlyphPath('M20 19l-3.35 -2', role: GlyphRole.line),
    GlyphPath('M4 7l3.75 2.4', role: GlyphRole.line),
    GlyphPath('M20 7l-3.75 2.4', role: GlyphRole.line),
  ]);

  static const calendarPlus = Glyph([
    GlyphPath(
      'M12.5 21h-6.5a2 2 0 0 1 -2 -2v-12a2 2 0 0 1 2 -2h12a2 2 0 0 1 2 2v5',
      role: GlyphRole.line,
    ),
    GlyphPath('M16 3v4', role: GlyphRole.line),
    GlyphPath('M8 3v4', role: GlyphRole.line),
    GlyphPath('M4 11h16', role: GlyphRole.line),
    GlyphPath('M16 19h6', role: GlyphRole.line),
    GlyphPath('M19 16v6', role: GlyphRole.line),
  ]);

  static const check = Glyph([
    GlyphPath('M5 12l5 5l10 -10', role: GlyphRole.line),
  ]);

  static const chevronDown = Glyph([
    GlyphPath('M6 9l6 6l6 -6', role: GlyphRole.line),
  ]);

  static const chevronLeft = Glyph([
    GlyphPath('M15 6l-6 6l6 6', role: GlyphRole.line),
  ], matchTextDirection: true);

  static const chevronRight = Glyph([
    GlyphPath('M9 6l6 6l-6 6', role: GlyphRole.line),
  ], matchTextDirection: true);

  static const circlePlayFilled = Glyph([
    GlyphPath(
      'M2 12a10 10 0 1 1 20 0a10 10 0 1 1 -20 0m6 -2.994v5.986a2 2 0 0 0 3.034 1.72l4.992 -2.994a2 2 0 0 0 0 -3.436l-4.992 -2.994a2 2 0 0 0 -3.034 1.718z',
      role: GlyphRole.line,
      solid: true,
    ),
  ]);

  static const circleX = Glyph([
    GlyphPath('M3 12a9 9 0 1 0 18 0a9 9 0 1 0 -18 0', role: GlyphRole.line),
    GlyphPath('M10 10l4 4m0 -4l-4 4', role: GlyphRole.line),
  ]);

  static const clock = Glyph([
    GlyphPath('M3 12a9 9 0 1 0 18 0a9 9 0 0 0 -18 0', role: GlyphRole.line),
    GlyphPath('M12 7v5l3 3', role: GlyphRole.line),
  ]);

  static const code = Glyph([
    GlyphPath('M7 8l-4 4l4 4', role: GlyphRole.line),
    GlyphPath('M17 8l4 4l-4 4', role: GlyphRole.line),
    GlyphPath('M14 4l-4 16', role: GlyphRole.line),
  ]);

  static const coffee = Glyph([
    GlyphPath(
      'M3 14c.83 .642 2.077 1.017 3.5 1c1.423 .017 2.67 -.358 3.5 -1c.83 -.642 2.077 -1.017 3.5 -1c1.423 -.017 2.67 .358 3.5 1',
      role: GlyphRole.line,
    ),
    GlyphPath(
      'M8 3a2.4 2.4 0 0 0 -1 2a2.4 2.4 0 0 0 1 2',
      role: GlyphRole.line,
    ),
    GlyphPath(
      'M12 3a2.4 2.4 0 0 0 -1 2a2.4 2.4 0 0 0 1 2',
      role: GlyphRole.line,
    ),
    GlyphPath(
      'M3 10h14v5a6 6 0 0 1 -6 6h-2a6 6 0 0 1 -6 -6v-5',
      role: GlyphRole.line,
    ),
    GlyphPath('M16.746 16.726a3 3 0 1 0 .252 -5.555', role: GlyphRole.line),
  ]);

  static const copy = Glyph([
    GlyphPath(
      'M7 9.667a2.667 2.667 0 0 1 2.667 -2.667h8.666a2.667 2.667 0 0 1 2.667 2.667v8.666a2.667 2.667 0 0 1 -2.667 2.667h-8.666a2.667 2.667 0 0 1 -2.667 -2.667l0 -8.666',
      role: GlyphRole.line,
    ),
    GlyphPath(
      'M4.012 16.737a2.005 2.005 0 0 1 -1.012 -1.737v-10c0 -1.1 .9 -2 2 -2h10c.75 0 1.158 .385 1.5 1',
      role: GlyphRole.line,
    ),
  ]);

  static const cube = Glyph([
    GlyphPath(
      'M21 16.008v-8.018a1.98 1.98 0 0 0 -1 -1.717l-7 -4.008a2.016 2.016 0 0 0 -2 0l-7 4.008c-.619 .355 -1 1.01 -1 1.718v8.018c0 .709 .381 1.363 1 1.717l7 4.008a2.016 2.016 0 0 0 2 0l7 -4.008c.619 -.355 1 -1.01 1 -1.718',
      role: GlyphRole.line,
    ),
    GlyphPath('M12 22v-10', role: GlyphRole.line),
    GlyphPath('M12 12l8.73 -5.04', role: GlyphRole.line),
    GlyphPath('M3.27 6.96l8.73 5.04', role: GlyphRole.line),
  ]);

  static const deviceFloppy = Glyph([
    GlyphPath(
      'M6 4h10l4 4v10a2 2 0 0 1 -2 2h-12a2 2 0 0 1 -2 -2v-12a2 2 0 0 1 2 -2',
      role: GlyphRole.line,
    ),
    GlyphPath('M10 14a2 2 0 1 0 4 0a2 2 0 1 0 -4 0', role: GlyphRole.line),
    GlyphPath('M14 4l0 4l-6 0l0 -4', role: GlyphRole.line),
  ]);

  static const deviceGamepad2 = Glyph([
    GlyphPath(
      'M12 5h3.5a5 5 0 0 1 0 10h-5.5l-4.015 4.227a2.3 2.3 0 0 1 -3.923 -2.035l1.634 -8.173a5 5 0 0 1 4.904 -4.019h3.4',
      role: GlyphRole.line,
    ),
    GlyphPath(
      'M14 15l4.07 4.284a2.3 2.3 0 0 0 3.925 -2.023l-1.6 -8.232',
      role: GlyphRole.line,
    ),
    GlyphPath('M8 9v2', role: GlyphRole.line),
    GlyphPath('M7 10h2', role: GlyphRole.line),
    GlyphPath('M14 10h2', role: GlyphRole.line),
  ]);

  static const dots = Glyph([
    GlyphPath('M4 12a1 1 0 1 0 2 0a1 1 0 1 0 -2 0', role: GlyphRole.line),
    GlyphPath('M11 12a1 1 0 1 0 2 0a1 1 0 1 0 -2 0', role: GlyphRole.line),
    GlyphPath('M18 12a1 1 0 1 0 2 0a1 1 0 1 0 -2 0', role: GlyphRole.line),
  ]);

  static const download = Glyph([
    GlyphPath(
      'M4 17v2a2 2 0 0 0 2 2h12a2 2 0 0 0 2 -2v-2',
      role: GlyphRole.line,
    ),
    GlyphPath('M7 11l5 5l5 -5', role: GlyphRole.line),
    GlyphPath('M12 4l0 12', role: GlyphRole.line),
  ]);

  static const downloadFilled = Glyph([
    GlyphPath(
      'M20 16a1 1 0 0 1 1 1v2a3 3 0 0 1 -3 3h-12a3 3 0 0 1 -3 -3v-2a1 1 0 0 1 2 0v2a1 1 0 0 0 1 1h12a1 1 0 0 0 1 -1v-2a1 1 0 0 1 1 -1m-8 -13a1 1 0 0 1 1 1v9.585l3.293 -3.292a1 1 0 0 1 1.414 1.414l-5 5a1 1 0 0 1 -.09 .08l.09 -.08a1 1 0 0 1 -.674 .292l-.033 .001h-.032l-.054 -.004l.086 .004a1 1 0 0 1 -.617 -.213a1 1 0 0 1 -.09 -.08l-5 -5a1 1 0 0 1 1.414 -1.414l3.293 3.292v-9.585a1 1 0 0 1 1 -1',
      role: GlyphRole.line,
      solid: true,
    ),
  ]);

  static const externalLink = Glyph([
    GlyphPath(
      'M12 6h-6a2 2 0 0 0 -2 2v10a2 2 0 0 0 2 2h10a2 2 0 0 0 2 -2v-6',
      role: GlyphRole.line,
    ),
    GlyphPath('M11 13l9 -9', role: GlyphRole.line),
    GlyphPath('M15 4h5v5', role: GlyphRole.line),
  ]);

  static const filter = Glyph([
    GlyphPath(
      'M4 4h16v2.172a2 2 0 0 1 -.586 1.414l-4.414 4.414v7l-6 2v-8.5l-4.48 -4.928a2 2 0 0 1 -.52 -1.345v-2.227',
      role: GlyphRole.body,
    ),
  ]);

  static const folder = Glyph([
    GlyphPath(
      'M5 4h4l3 3h7a2 2 0 0 1 2 2v8a2 2 0 0 1 -2 2h-14a2 2 0 0 1 -2 -2v-11a2 2 0 0 1 2 -2',
      role: GlyphRole.line,
    ),
  ]);

  static const gitBranch = Glyph([
    GlyphPath('M5 18a2 2 0 1 0 4 0a2 2 0 1 0 -4 0', role: GlyphRole.line),
    GlyphPath('M5 6a2 2 0 1 0 4 0a2 2 0 1 0 -4 0', role: GlyphRole.line),
    GlyphPath('M15 6a2 2 0 1 0 4 0a2 2 0 1 0 -4 0', role: GlyphRole.line),
    GlyphPath('M7 8l0 8', role: GlyphRole.line),
    GlyphPath('M9 18h6a2 2 0 0 0 2 -2v-5', role: GlyphRole.line),
    GlyphPath('M14 14l3 -3l3 3', role: GlyphRole.line),
  ]);

  static const heart = Glyph([
    GlyphPath(
      'M19.5 12.572l-7.5 7.428l-7.5 -7.428a5 5 0 1 1 7.5 -6.566a5 5 0 1 1 7.5 6.572',
      role: GlyphRole.line,
    ),
  ]);

  static const heartHandshake = Glyph([
    GlyphPath(
      'M19.5 12.572l-7.5 7.428l-7.5 -7.428a5 5 0 1 1 7.5 -6.566a5 5 0 1 1 7.5 6.572',
      role: GlyphRole.line,
    ),
    GlyphPath(
      'M12 6l-3.293 3.293a1 1 0 0 0 0 1.414l.543 .543c.69 .69 1.81 .69 2.5 0l1 -1a3.182 3.182 0 0 1 4.5 0l2.25 2.25',
      role: GlyphRole.line,
    ),
    GlyphPath('M12.5 15.5l2 2', role: GlyphRole.line),
    GlyphPath('M15 13l2 2', role: GlyphRole.line),
  ]);

  static const history = Glyph([
    GlyphPath('M12 7v5l3 3', role: GlyphRole.line),
    GlyphPath('M13 20.94a9 9 0 1 0 -4.087 -.49', role: GlyphRole.line),
    GlyphPath('M4 21h5v-5', role: GlyphRole.line),
  ]);

  static const home = Glyph([
    GlyphPath('M5 12l-2 0l9 -9l9 9l-2 0', role: GlyphRole.line),
    GlyphPath(
      'M5 12v7a2 2 0 0 0 2 2h10a2 2 0 0 0 2 -2v-7',
      role: GlyphRole.line,
    ),
    GlyphPath(
      'M9 21v-6a2 2 0 0 1 2 -2h2a2 2 0 0 1 2 2v6',
      role: GlyphRole.line,
    ),
  ]);

  static const infoCircle = Glyph([
    GlyphPath('M3 12a9 9 0 1 0 18 0a9 9 0 0 0 -18 0', role: GlyphRole.line),
    GlyphPath('M12 9h.01', role: GlyphRole.line),
    GlyphPath('M11 12h1v4h1', role: GlyphRole.line),
  ]);

  static const layoutGrid = Glyph([
    GlyphPath(
      'M4 5a1 1 0 0 1 1 -1h4a1 1 0 0 1 1 1v4a1 1 0 0 1 -1 1h-4a1 1 0 0 1 -1 -1l0 -4',
      role: GlyphRole.line,
    ),
    GlyphPath(
      'M14 5a1 1 0 0 1 1 -1h4a1 1 0 0 1 1 1v4a1 1 0 0 1 -1 1h-4a1 1 0 0 1 -1 -1l0 -4',
      role: GlyphRole.line,
    ),
    GlyphPath(
      'M4 15a1 1 0 0 1 1 -1h4a1 1 0 0 1 1 1v4a1 1 0 0 1 -1 1h-4a1 1 0 0 1 -1 -1l0 -4',
      role: GlyphRole.line,
    ),
    GlyphPath(
      'M14 15a1 1 0 0 1 1 -1h4a1 1 0 0 1 1 1v4a1 1 0 0 1 -1 1h-4a1 1 0 0 1 -1 -1l0 -4',
      role: GlyphRole.line,
    ),
  ]);

  static const link = Glyph([
    GlyphPath('M9 15l6 -6', role: GlyphRole.line),
    GlyphPath(
      'M11 6l.463 -.536a5 5 0 0 1 7.071 7.072l-.534 .464',
      role: GlyphRole.line,
    ),
    GlyphPath(
      'M13 18l-.397 .534a5.068 5.068 0 0 1 -7.127 0a4.972 4.972 0 0 1 0 -7.071l.524 -.463',
      role: GlyphRole.line,
    ),
  ]);

  static const list = Glyph([
    GlyphPath('M9 6l11 0', role: GlyphRole.line),
    GlyphPath('M9 12l11 0', role: GlyphRole.line),
    GlyphPath('M9 18l11 0', role: GlyphRole.line),
    GlyphPath('M5 6l0 .01', role: GlyphRole.line),
    GlyphPath('M5 12l0 .01', role: GlyphRole.line),
    GlyphPath('M5 18l0 .01', role: GlyphRole.line),
  ]);

  static const memory = Glyph([
    GlyphPath('M12 11v2', role: GlyphRole.line),
    GlyphPath('M16 11v2', role: GlyphRole.line),
    GlyphPath(
      'M3 7h18a1 1 0 0 1 1 1v1a1 1 0 0 1 -1 1a1 1 0 0 0 -1 1v1a1 1 0 0 0 1 1a1 1 0 0 1 1 1v2a1 1 0 0 1 -1 1h-18a1 1 0 0 1 -1 -1v-2a1 1 0 0 1 1 -1a1 1 0 0 0 1 -1v-1a1 1 0 0 0 -1 -1a1 1 0 0 1 -1 -1v-1a1 1 0 0 1 1 -1',
      role: GlyphRole.line,
    ),
    GlyphPath('M8 11v2', role: GlyphRole.line),
    GlyphPath('M4 17v2', role: GlyphRole.line),
    GlyphPath('M7 17v2', role: GlyphRole.line),
    GlyphPath('M10 17v2', role: GlyphRole.line),
    GlyphPath('M20 17v2', role: GlyphRole.line),
    GlyphPath('M17 17v2', role: GlyphRole.line),
    GlyphPath('M13 17v2', role: GlyphRole.line),
  ]);

  static const moon = Glyph([
    GlyphPath(
      'M12 3c.132 0 .263 0 .393 0a7.5 7.5 0 0 0 7.92 12.446a9 9 0 1 1 -8.313 -12.454l0 .008',
      role: GlyphRole.line,
    ),
  ]);

  static const palette = Glyph([
    GlyphPath(
      'M12 21a9 9 0 0 1 0 -18c4.97 0 9 3.582 9 8c0 1.06 -.474 2.078 -1.318 2.828c-.844 .75 -1.989 1.172 -3.182 1.172h-2.5a2 2 0 0 0 -1 3.75a1.3 1.3 0 0 1 -1 2.25',
      role: GlyphRole.line,
    ),
    GlyphPath('M7.5 10.5a1 1 0 1 0 2 0a1 1 0 1 0 -2 0', role: GlyphRole.line),
    GlyphPath('M11.5 7.5a1 1 0 1 0 2 0a1 1 0 1 0 -2 0', role: GlyphRole.line),
    GlyphPath('M15.5 10.5a1 1 0 1 0 2 0a1 1 0 1 0 -2 0', role: GlyphRole.line),
  ]);

  static const pencil = Glyph([
    GlyphPath(
      'M4 20h4l10.5 -10.5a2.828 2.828 0 1 0 -4 -4l-10.5 10.5v4',
      role: GlyphRole.line,
    ),
    GlyphPath('M13.5 6.5l4 4', role: GlyphRole.line),
  ]);

  static const photo = Glyph([
    GlyphPath('M15 8h.01', role: GlyphRole.line),
    GlyphPath(
      'M3 6a3 3 0 0 1 3 -3h12a3 3 0 0 1 3 3v12a3 3 0 0 1 -3 3h-12a3 3 0 0 1 -3 -3v-12',
      role: GlyphRole.line,
    ),
    GlyphPath(
      'M3 16l5 -5c.928 -.893 2.072 -.893 3 0l5 5',
      role: GlyphRole.line,
    ),
    GlyphPath(
      'M14 14l1 -1c.928 -.893 2.072 -.893 3 0l3 3',
      role: GlyphRole.line,
    ),
  ]);

  static const pinned = Glyph([
    GlyphPath('M9 4v6l-2 4v2h10v-2l-2 -4v-6', role: GlyphRole.line),
    GlyphPath('M12 16l0 5', role: GlyphRole.line),
    GlyphPath('M8 4l8 0', role: GlyphRole.line),
  ]);

  static const pinnedFilled = Glyph([
    GlyphPath(
      'M16 3a1 1 0 0 1 .117 1.993l-.117 .007v4.764l1.894 3.789a1 1 0 0 1 .1 .331l.006 .116v2a1 1 0 0 1 -.883 .993l-.117 .007h-4v4a1 1 0 0 1 -1.993 .117l-.007 -.117v-4h-4a1 1 0 0 1 -.993 -.883l-.007 -.117v-2a1 1 0 0 1 .06 -.34l.046 -.107l1.894 -3.791v-4.762a1 1 0 0 1 -.117 -1.993l.117 -.007h8z',
      role: GlyphRole.line,
      solid: true,
    ),
  ]);

  static const playerPause = Glyph([
    GlyphPath(
      'M6 6a1 1 0 0 1 1 -1h2a1 1 0 0 1 1 1v12a1 1 0 0 1 -1 1h-2a1 1 0 0 1 -1 -1l0 -12',
      role: GlyphRole.line,
    ),
    GlyphPath(
      'M14 6a1 1 0 0 1 1 -1h2a1 1 0 0 1 1 1v12a1 1 0 0 1 -1 1h-2a1 1 0 0 1 -1 -1l0 -12',
      role: GlyphRole.line,
    ),
  ]);

  static const playerPlay = Glyph([
    GlyphPath('M7 4v16l13 -8l-13 -8', role: GlyphRole.line),
  ]);

  static const playerPlayFilled = Glyph([
    GlyphPath(
      'M6 4v16a1 1 0 0 0 1.524 .852l13 -8a1 1 0 0 0 0 -1.704l-13 -8a1 1 0 0 0 -1.524 .852z',
      role: GlyphRole.line,
      solid: true,
    ),
  ]);

  static const plus = Glyph([
    GlyphPath('M12 5l0 14', role: GlyphRole.line),
    GlyphPath('M5 12l14 0', role: GlyphRole.line),
  ]);

  static const power = Glyph([
    GlyphPath('M7 6a7.75 7.75 0 1 0 10 0', role: GlyphRole.line),
    GlyphPath('M12 4l0 8', role: GlyphRole.line),
  ]);

  static const puzzle = Glyph([
    GlyphPath(
      'M4 7h3a1 1 0 0 0 1 -1v-1a2 2 0 0 1 4 0v1a1 1 0 0 0 1 1h3a1 1 0 0 1 1 1v3a1 1 0 0 0 1 1h1a2 2 0 0 1 0 4h-1a1 1 0 0 0 -1 1v3a1 1 0 0 1 -1 1h-3a1 1 0 0 1 -1 -1v-1a2 2 0 0 0 -4 0v1a1 1 0 0 1 -1 1h-3a1 1 0 0 1 -1 -1v-3a1 1 0 0 1 1 -1h1a2 2 0 0 0 0 -4h-1a1 1 0 0 1 -1 -1v-3a1 1 0 0 1 1 -1',
      role: GlyphRole.line,
    ),
  ]);

  static const refresh = Glyph([
    GlyphPath('M20 11a8.1 8.1 0 0 0 -15.5 -2m-.5 -4v4h4', role: GlyphRole.line),
    GlyphPath('M4 13a8.1 8.1 0 0 0 15.5 2m.5 4v-4h-4', role: GlyphRole.line),
  ]);

  static const reload = Glyph([
    GlyphPath(
      'M19.933 13.041a8 8 0 1 1 -9.925 -8.788c3.899 -1 7.935 1.007 9.425 4.747',
      role: GlyphRole.line,
    ),
    GlyphPath('M20 4v5h-5', role: GlyphRole.line),
  ]);

  static const restore = Glyph([
    GlyphPath('M3.06 13a9 9 0 1 0 .49 -4.087', role: GlyphRole.line),
    GlyphPath('M3 4.001v5h5', role: GlyphRole.line),
    GlyphPath('M11 12a1 1 0 1 0 2 0a1 1 0 1 0 -2 0', role: GlyphRole.line),
  ]);

  static const search = Glyph([
    GlyphPath('M3 10a7 7 0 1 0 14 0a7 7 0 1 0 -14 0', role: GlyphRole.line),
    GlyphPath('M21 21l-6 -6', role: GlyphRole.line),
  ]);

  static const settings = Glyph([
    GlyphPath(
      'M10.325 4.317c.426 -1.756 2.924 -1.756 3.35 0a1.724 1.724 0 0 0 2.573 1.066c1.543 -.94 3.31 .826 2.37 2.37a1.724 1.724 0 0 0 1.065 2.572c1.756 .426 1.756 2.924 0 3.35a1.724 1.724 0 0 0 -1.066 2.573c.94 1.543 -.826 3.31 -2.37 2.37a1.724 1.724 0 0 0 -2.572 1.065c-.426 1.756 -2.924 1.756 -3.35 0a1.724 1.724 0 0 0 -2.573 -1.066c-1.543 .94 -3.31 -.826 -2.37 -2.37a1.724 1.724 0 0 0 -1.065 -2.572c-1.756 -.426 -1.756 -2.924 0 -3.35a1.724 1.724 0 0 0 1.066 -2.573c-.94 -1.543 .826 -3.31 2.37 -2.37c1 .608 2.296 .07 2.572 -1.065',
      role: GlyphRole.line,
    ),
    GlyphPath('M9 12a3 3 0 1 0 6 0a3 3 0 0 0 -6 0', role: GlyphRole.line),
  ]);

  static const sortAscendingLetters = Glyph([
    GlyphPath(
      'M15 10v-5c0 -1.38 .62 -2 2 -2s2 .62 2 2v5m0 -3h-4',
      role: GlyphRole.line,
    ),
    GlyphPath('M19 21h-4l4 -7h-4', role: GlyphRole.line),
    GlyphPath('M4 15l3 3l3 -3', role: GlyphRole.line),
    GlyphPath('M7 6v12', role: GlyphRole.line),
  ]);

  static const squareCheck = Glyph([
    GlyphPath(
      'M3 5a2 2 0 0 1 2 -2h14a2 2 0 0 1 2 2v14a2 2 0 0 1 -2 2h-14a2 2 0 0 1 -2 -2v-14',
      role: GlyphRole.line,
    ),
    GlyphPath('M9 12l2 2l4 -4', role: GlyphRole.line),
  ]);

  static const stack2 = Glyph([
    GlyphPath('M12 4l-8 4l8 4l8 -4l-8 -4', role: GlyphRole.line),
    GlyphPath('M4 12l8 4l8 -4', role: GlyphRole.line),
    GlyphPath('M4 16l8 4l8 -4', role: GlyphRole.line),
  ]);

  static const stack2Filled = Glyph([
    GlyphPath(
      'M20.894 15.553a1 1 0 0 1 -.447 1.341l-8 4a1 1 0 0 1 -.894 0l-8 -4a1 1 0 0 1 .894 -1.788l7.553 3.774l7.554 -3.775a1 1 0 0 1 1.341 .447m0 -4a1 1 0 0 1 -.447 1.341l-8 4a1 1 0 0 1 -.894 0l-8 -4a1 1 0 0 1 .894 -1.788l7.552 3.775l7.554 -3.775a1 1 0 0 1 1.341 .447m-8.887 -8.552q .056 0 .111 .007l.111 .02l.086 .024l.012 .006l.012 .002l.029 .014l.05 .019l.016 .009l.012 .005l8 4a1 1 0 0 1 0 1.788l-8 4a1 1 0 0 1 -.894 0l-8 -4a1 1 0 0 1 0 -1.788l8 -4l.011 -.005l.018 -.01l.078 -.032l.011 -.002l.013 -.006l.086 -.024l.11 -.02l.056 -.005z',
      role: GlyphRole.line,
      solid: true,
    ),
  ]);

  static const star = Glyph([
    GlyphPath(
      'M12 17.75l-6.172 3.245l1.179 -6.873l-5 -4.867l6.9 -1l3.086 -6.253l3.086 6.253l6.9 1l-5 4.867l1.179 6.873l-6.158 -3.245',
      role: GlyphRole.line,
    ),
  ]);

  static const terminal = Glyph([
    GlyphPath('M5 7l5 5l-5 5', role: GlyphRole.line),
    GlyphPath('M12 19l7 0', role: GlyphRole.line),
  ]);

  static const trash = Glyph([
    GlyphPath('M4 7l16 0', role: GlyphRole.line),
    GlyphPath('M10 11l0 6', role: GlyphRole.line),
    GlyphPath('M14 11l0 6', role: GlyphRole.line),
    GlyphPath(
      'M5 7l1 12a2 2 0 0 0 2 2h8a2 2 0 0 0 2 -2l1 -12',
      role: GlyphRole.line,
    ),
    GlyphPath('M9 7v-3a1 1 0 0 1 1 -1h4a1 1 0 0 1 1 1v3', role: GlyphRole.line),
  ]);

  static const trendingUp = Glyph([
    GlyphPath('M3 17l6 -6l4 4l8 -8', role: GlyphRole.line),
    GlyphPath('M14 7l7 0l0 7', role: GlyphRole.line),
  ]);

  static const user = Glyph([
    GlyphPath('M8 7a4 4 0 1 0 8 0a4 4 0 0 0 -8 0', role: GlyphRole.line),
    GlyphPath(
      'M6 21v-2a4 4 0 0 1 4 -4h4a4 4 0 0 1 4 4v2',
      role: GlyphRole.line,
    ),
  ]);

  static const world = Glyph([
    GlyphPath('M3 12a9 9 0 1 0 18 0a9 9 0 0 0 -18 0', role: GlyphRole.line),
    GlyphPath('M3.6 9h16.8', role: GlyphRole.line),
    GlyphPath('M3.6 15h16.8', role: GlyphRole.line),
    GlyphPath('M11.5 3a17 17 0 0 0 0 18', role: GlyphRole.line),
    GlyphPath('M12.5 3a17 17 0 0 1 0 18', role: GlyphRole.line),
  ]);

  static const x = Glyph([
    GlyphPath('M18 6l-12 12', role: GlyphRole.line),
    GlyphPath('M6 6l12 12', role: GlyphRole.line),
  ]);
}
