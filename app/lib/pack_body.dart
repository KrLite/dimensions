import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart' show PlatformException;
import 'package:flutter/widgets.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:font_awesome_flutter/font_awesome_flutter.dart';
import 'package:flutter_widget_from_html_core/flutter_widget_from_html_core.dart';
import 'package:html/dom.dart' as dom;
import 'package:markdown/markdown.dart' as md;
import 'package:prism_ui/prism_ui.dart';

import 'motion.dart';

import 'package:video_player/video_player.dart';

import 'pack_media.dart';
import 'strings.dart';

class PackBody extends StatefulWidget {
  const PackBody({
    super.key,
    required this.body,
    required this.curseforge,
    required this.media,
    required this.open,
  });

  final String body;
  final bool curseforge;
  final PackMedia media;
  final ValueChanged<String> open;

  @override
  State<PackBody> createState() => _PackBodyState();
}

class _PackBodyState extends State<PackBody> {
  String? _html;

  @override
  void didUpdateWidget(PackBody oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.body != widget.body ||
        oldWidget.curseforge != widget.curseforge) {
      _html = null;
    }
  }

  @override
  Widget build(BuildContext context) {
    final PackBody(:body, :curseforge, :open) = widget;
    final colors = context.colorScheme;
    final rgb = colors.primary.toARGB32() & 0xffffff;
    final link = '#${rgb.toRadixString(16).padLeft(6, '0')}';
    return HtmlWidget(
      _html ??= curseforge
          ? body
          : md.markdownToHtml(
              body,
              extensionSet: md.ExtensionSet.gitHubFlavored,
            ),
      key: ValueKey((curseforge, body, widget.media.preview)),
      factoryBuilder: () => _BodyFactory(widget.media),
      textStyle: AppTextStyle.subheadline
          .of(context)
          .copyWith(color: colors.onSurface, height: 1.45),
      rebuildTriggers: [link, open],
      customStylesBuilder: (element) => switch (element.localName) {
        'a' when element.attributes.containsKey('href') => {'color': link},
        'h1' => const {'font-size': '1.55em'},
        'h2' => const {'font-size': '1.3em'},
        'h5' || 'h6' => const {'font-size': '1em', 'margin': '1em 0'},
        'blockquote' => const {
          'margin': '1em 0',
          'padding-left': '1em',
          'border-left': '2px solid',
        },
        'figure' => const {'margin': '1em 0'},
        'th' || 'td' => const {'padding': '4px 8px'},
        _ => null,
      },
      onTapUrl: (value) {
        final uri = _https(value);
        if (uri != null) open(uri.toString());
        return true;
      },
      onLoadingBuilder: (_, _, _) => Center(
        child: AppActivity(semanticLabel: t.modpacks.loadingDescription),
      ),
    );
  }
}

// Require a DNS name, not an IP literal, a single-label host or a local suffix.
final _domain = RegExp(
  r'^(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z](?:[a-z0-9-]{0,61}[a-z0-9])?$',
);
final _local = RegExp(r'\.(?:localhost|local|lan|internal|home|home\.arpa)$');

Uri? _https(String? value) {
  if (value == null || value.contains(r'\')) return null;
  final uri = Uri.tryParse(value.trim());
  if (uri == null ||
      !uri.isScheme('https') ||
      uri.userInfo.isNotEmpty ||
      uri.port < 1 ||
      uri.port > 65535 ||
      !_domain.hasMatch(uri.host) ||
      _local.hasMatch(uri.host)) {
    return null;
  }
  return uri;
}

final _safeStyle = RegExp(
  r'^(?:text-align:\s*(?:left|right|center|justify)|font-weight:\s*(?:bold|[1-9]00)|font-style:\s*italic|text-decoration:\s*(?:underline|line-through))$',
  caseSensitive: false,
);

class _BodyFactory extends WidgetFactory {
  _BodyFactory(this.media);

  final PackMedia media;
  final _pictures = <Uri, Future<PackPicture?>>{};

  @override
  Widget buildTooltip(BuildTree tree, Widget child, String message) =>
      Tooltip(message: message, child: child);

  @override
  Widget? buildText(
    BuildTree tree,
    InheritedProperties resolved,
    InlineSpan text,
  ) {
    final child = super.buildText(tree, resolved, text);
    final tag = tree.element.localName;
    if (tag == null ||
        !const {'h1', 'h2', 'h3', 'h4', 'h5', 'h6'}.contains(tag)) {
      return child;
    }
    return Semantics(headingLevel: int.parse(tag[1]), child: child);
  }

  @override
  Widget? buildGestureDetector(
    BuildTree tree,
    Widget child,
    GestureRecognizer recognizer,
  ) {
    if (recognizer is! TapGestureRecognizer) return child;
    return Semantics(
      link: true,
      child: PressRegion(
        onTap: recognizer.onTap,
        overlay: PressRegion.hoverOverlay,
        child: child,
      ),
    );
  }

  // This runs on the parsed DOM before the renderer processes styles, links
  // or image sources. Never pass an untrusted image to its file/asset loaders.
  @override
  Widget? customWidgetBuilder(dom.Element element) {
    final attrs = element.attributes;
    switch (element.localName) {
      case 'script' ||
          'style' ||
          'object' ||
          'embed' ||
          'svg' ||
          'math' ||
          'template' ||
          'title' ||
          'head':
        return const SizedBox.shrink();
      case 'iframe' || 'video':
        return _video(element);
      case 'img':
        return InlineCustomWidget(child: _image(element));
      case 'input' when attrs['type'] == 'checkbox':
        return InlineCustomWidget(
          alignment: PlaceholderAlignment.middle,
          child: SizedBox.square(
            dimension: 18,
            child: Checkbox(
              value: attrs.containsKey('checked'),
              onChanged: null,
            ),
          ),
        );
      case 'details'
          when !element.children.any((e) => e.localName == 'summary'):
        element.nodes.insert(
          0,
          dom.Element.tag('summary')..text = t.common.details,
        );
    }

    final style = attrs.remove('style');
    attrs.removeWhere(
      (name, value) => switch (name) {
        'href' => element.localName != 'a' || _https(value) == null,
        'align' => !const {
          'left',
          'center',
          'right',
          'justify',
        }.contains(value),
        'dir' => value != 'rtl' && value != 'ltr',
        'colspan' || 'rowspan' => switch (int.tryParse(value) ?? 0) {
          >= 1 && <= 100 => false,
          _ => true,
        },
        'title' || 'open' || 'start' || 'reversed' => false,
        _ => true,
      },
    );
    if (style != null) {
      final safe = style
          .split(';')
          .map((s) => s.trim())
          .where(_safeStyle.hasMatch);
      attrs['style'] = safe.join(';');
    }
    return null;
  }

  // Render a preview, never an executable iframe from a project description.
  Widget _video(dom.Element element) {
    final attrs = element.attributes;
    final source = _https(
      attrs['src'] ?? element.querySelector('source[src]')?.attributes['src'],
    );
    if (source == null) return const SizedBox.shrink();
    var target = source;
    var poster = _https(attrs['poster']);
    if (element.localName == 'iframe') {
      final parts = source.pathSegments;
      final youtube = const {
        'youtube.com',
        'www.youtube.com',
        'www.youtube-nocookie.com',
        'youtube-nocookie.com',
      };
      if (youtube.contains(source.host) &&
          parts.length == 2 &&
          parts.first == 'embed' &&
          RegExp(r'^[\w-]{11}$').hasMatch(parts.last)) {
        target = Uri.https('www.youtube.com', '/watch', {'v': parts.last});
        poster = Uri.https('i.ytimg.com', '/vi/${parts.last}/hqdefault.jpg');
      } else if (source.host == 'player.vimeo.com' &&
          parts.length == 2 &&
          parts.first == 'video' &&
          int.tryParse(parts.last) != null) {
        target = Uri.https('vimeo.com', '/${parts.last}');
      } else {
        return const SizedBox.shrink();
      }
    }
    return _Video(
      source: element.localName == 'video' ? target : null,
      media: media,
      title: attrs['title'] ?? t.modpacks.playVideo,
      open: () => onTapUrl(target.toString()),
      poster: poster == null
          ? null
          : _image(
              dom.Element.tag('img')..attributes['src'] = poster.toString(),
            ),
    );
  }

  Widget _image(dom.Element element) {
    final attrs = element.attributes;
    final uri = _https(attrs['src'] ?? attrs['data-src']);
    final alt = attrs['alt']?.trim();
    String? label = alt != null && alt.isNotEmpty ? alt : attrs['title'];
    for (
      var parent = element.parent;
      label == null && parent != null;
      parent = parent.parent
    ) {
      if (parent.localName == 'a') {
        label = _https(parent.attributes['href'])?.host;
      }
    }
    final fallback = label == null ? const SizedBox.shrink() : Text(label);
    if (uri == null) return fallback;

    double? dimension(String name) {
      final size = double.tryParse(attrs[name] ?? '');
      return size != null && size.isFinite && size > 0 ? size : null;
    }

    final width = dimension('width');
    final height = width == null ? dimension('height') : null;
    return Builder(
      builder: (_) => FutureBuilder<PackPicture?>(
        future: _pictures.putIfAbsent(uri, () => _load(uri)),
        builder: (_, snapshot) {
          final picture = snapshot.data;
          if (picture == null) return fallback;
          if (picture.svg) {
            return SvgPicture.file(
              picture.file,
              width: width,
              height: height,
              semanticsLabel: label,
              errorBuilder: (_, _, _) => fallback,
            );
          }
          return Image.file(
            picture.file,
            width: width,
            height: height,
            fit: BoxFit.contain,
            semanticLabel: label,
            excludeFromSemantics: label == null,
            errorBuilder: (_, _, _) => fallback,
          );
        },
      ),
    );
  }

  Future<PackPicture?> _load(Uri uri) => media.picture(uri.toString());
}

// Hosted embeds open their watch page. Direct video sources opt in to the
// platform player only after a click, never while browsing project results.
class _Video extends StatefulWidget {
  const _Video({
    required this.source,
    required this.media,
    required this.title,
    required this.poster,
    required this.open,
  });
  final Uri? source;
  final PackMedia media;
  final String title;
  final Widget? poster;
  final VoidCallback open;
  @override
  State<_Video> createState() => _VideoState();
}

class _VideoState extends State<_Video> {
  VideoPlayerController? player;
  bool failed = false;
  bool loading = false;

  @override
  void dispose() {
    player?.dispose();
    super.dispose();
  }

  Future<void> toggle() async {
    final uri = widget.source;
    if (uri == null) {
      widget.open();
      return;
    }
    if (loading) return;
    try {
      if (failed || player?.value.hasError == true) {
        await player?.dispose();
        if (!mounted) return;
        setState(() {
          failed = false;
          player = null;
        });
      }
      final current = player;
      if (current != null) {
        if (!current.value.isInitialized) return;
        return current.value.isPlaying
            ? await current.pause()
            : await current.play();
      }
      setState(() => loading = true);
      final file = await widget.media.file(uri.toString(), 'video');
      if (!mounted) return;
      if (file == null) {
        setState(() {
          loading = false;
          failed = true;
        });
        return;
      }
      final next = VideoPlayerController.file(file);
      setState(() {
        loading = false;
        player = next;
      });
      await next.initialize().timeout(const Duration(seconds: 20));
      if (mounted) await next.play();
    } on PlatformException {
      if (mounted) {
        setState(() {
          loading = false;
          failed = true;
        });
      }
    } on TimeoutException {
      if (mounted) {
        setState(() {
          loading = false;
          failed = true;
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final controller = player;
    if (controller == null) return surface(null);
    return ValueListenableBuilder(
      valueListenable: controller,
      builder: (_, value, _) => surface(value),
    );
  }

  Widget surface(VideoPlayerValue? value) {
    final external = widget.source == null;
    final error = failed || value?.hasError == true;
    final ready = !error && value?.isInitialized == true;
    final playing = ready && value!.isPlaying;
    final loading = this.loading || (!error && value != null && !ready);
    return Semantics(
      label: playing ? t.common.pause : widget.title,
      button: true,
      child: PressSurface(
        shape: AppShape.md,
        clipsChild: true,
        fill: const Color(0xff202124),
        onPressed: toggle,
        child: AspectRatio(
          aspectRatio: 16 / 9,
          child: Stack(
            alignment: Alignment.center,
            children: [
              if (ready)
                AspectRatio(
                  aspectRatio: value!.aspectRatio,
                  child: VideoPlayer(player!),
                )
              else if (widget.poster case final poster?)
                Positioned.fill(child: poster),
              if (loading)
                AppActivity(semanticLabel: widget.title)
              else if (!playing)
                FaIcon(
                  external
                      ? FontAwesomeIcons.arrowUpRightFromSquare
                      : FontAwesomeIcons.solidCirclePlay,
                  size: 36,
                  color: const Color(0xffffffff),
                ),
            ],
          ),
        ),
      ),
    );
  }
}
