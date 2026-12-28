import 'dart:io';
import 'dart:typed_data';

import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:flutter_widget_from_html_core/flutter_widget_from_html_core.dart';
import 'package:html/dom.dart' as dom;
import 'package:markdown/markdown.dart' as md;
import 'package:prism_ui/prism_ui.dart';

import 'strings.dart';

class PackBody extends StatelessWidget {
  const PackBody({
    super.key,
    required this.body,
    required this.curseforge,
    required this.open,
  });

  final String body;
  final bool curseforge;
  final ValueChanged<String> open;

  @override
  Widget build(BuildContext context) {
    final colors = context.colorScheme;
    final rgb = colors.primary.toARGB32() & 0xffffff;
    final link = '#${rgb.toRadixString(16).padLeft(6, '0')}';
    return HtmlWidget(
      curseforge
          ? body
          : md.markdownToHtml(
              body,
              extensionSet: md.ExtensionSet.gitHubFlavored,
            ),
      key: ValueKey((curseforge, body)),
      factoryBuilder: _BodyFactory.new,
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
        child: ActivityIndicator(
          semanticLabel: tr('Loading description', '正在加载介绍'),
        ),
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

typedef _Picture = ({Uint8List bytes, bool svg});

class _BodyFactory extends WidgetFactory {
  HttpClient? _client;
  final _pictures = <Uri, Future<_Picture?>>{};

  @override
  void dispose() {
    _client?.close(force: true);
    super.dispose();
  }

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
          'iframe' ||
          'object' ||
          'embed' ||
          'svg' ||
          'math' ||
          'template' ||
          'title' ||
          'head':
        return const SizedBox.shrink();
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
          dom.Element.tag('summary')..text = tr('Details', '详情'),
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

  Widget _image(dom.Element element) {
    final attrs = element.attributes;
    final uri = _https(attrs['src']);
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
      builder: (_) => FutureBuilder<_Picture?>(
        future: _pictures.putIfAbsent(uri, () => _load(uri)),
        builder: (_, snapshot) {
          final picture = snapshot.data;
          if (picture == null) return fallback;
          if (picture.svg) {
            return SvgPicture.memory(
              picture.bytes,
              width: width,
              height: height,
              semanticsLabel: label,
              errorBuilder: (_, _, _) => fallback,
            );
          }
          return Image.memory(
            picture.bytes,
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

  Future<_Picture?> _load(Uri uri) async {
    const timeout = Duration(seconds: 15);
    final client = _client ??= HttpClient()
      ..connectionTimeout = timeout
      ..maxConnectionsPerHost = 6
      ..connectionFactory = _connect
      ..findProxy = (_) => 'DIRECT';
    for (var redirects = 0; redirects <= 5; redirects++) {
      final request = await client.getUrl(uri);
      request.followRedirects = false;
      final response = await request.close().timeout(
        timeout,
        onTimeout: () {
          request.abort();
          throw HttpException('Image timeout', uri: uri);
        },
      );
      if (response.statusCode != HttpStatus.ok) {
        await response.listen(null).cancel();
        if (!response.isRedirect) return null;
        final location = response.headers.value(HttpHeaders.locationHeader);
        if (location == null) return null;
        final next = _https(uri.resolve(location).toString());
        if (next == null) return null;
        uri = next;
        continue;
      }
      final bytes = BytesBuilder(copy: false);
      await for (final chunk in response.timeout(timeout)) {
        if (bytes.length + chunk.length > 16 * 1024 * 1024) return null;
        bytes.add(chunk);
      }
      if (bytes.isEmpty) return null;
      return (
        bytes: bytes.takeBytes(),
        svg:
            response.headers.contentType?.mimeType == 'image/svg+xml' ||
            uri.path.toLowerCase().endsWith('.svg'),
      );
    }
    return null;
  }
}

// Pin the validated address for the connection, but keep the DNS name for TLS.
Future<ConnectionTask<Socket>> _connect(Uri uri, String? _, int? _) async {
  final addresses = await InternetAddress.lookup(uri.host);
  final address = addresses.where((address) {
    final bytes = address.rawAddress;
    if (address.type == InternetAddressType.IPv6) {
      return bytes[0] & 0xe0 == 0x20;
    }
    return switch ((bytes[0], bytes[1])) {
      (0 || 10 || 127 || >= 224, _) ||
      (169, 254) ||
      (192, 168) ||
      (100, >= 64 && <= 127) ||
      (172, >= 16 && <= 31) ||
      (198, 18 || 19) => false,
      _ => true,
    };
  }).firstOrNull;
  if (address == null) throw const SocketException('No public image address');
  final task = await Socket.startConnect(address, uri.port);
  return ConnectionTask.fromSocket(
    task.socket.then((socket) => SecureSocket.secure(socket, host: uri.host)),
    task.cancel,
  );
}
