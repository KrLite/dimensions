import 'dart:math' show max, min;

import 'package:flutter/widgets.dart';
import 'package:prism_ui/prism_ui.dart';

import 'src/rust/api.dart';
import 'strings.dart';

class DependencyGraph extends StatefulWidget {
  const DependencyGraph({super.key, required this.plan, this.compact = false});
  final bool compact;

  final ModPlan plan;

  @override
  State<DependencyGraph> createState() => _DependencyGraphState();
}

class _DependencyGraphState extends State<DependencyGraph> {
  int _selected = 0;

  @override
  void didUpdateWidget(DependencyGraph oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.plan != widget.plan) _selected = 0;
  }

  @override
  Widget build(BuildContext context) {
    final plan = widget.plan;
    final releases = plan.releases;
    if (releases.isEmpty) {
      return Center(
        child: Text(
          tr('No files to install', '没有需要安装的文件'),
          style: context.listSubtitleStyle,
        ),
      );
    }
    final colors = context.colorScheme;
    final pending = plan.files.toSet();
    final index = {
      for (var i = 0; i < releases.length; i++) releases[i].filename: i,
    };
    final parents = <int>{};
    final branches = <int, Set<int>>{};
    for (final edge in plan.edges) {
      final from = index[edge.parent]!;
      final to = index[edge.child]!;
      if (to == _selected && from != to) {
        parents.add(from);
      } else {
        (branches[from] ??= {}).add(to);
      }
    }
    final children = branches.remove(_selected) ?? const <int>{};
    final selectedName = releases[_selected].filename;
    // Reserve separate tracks for both directions at the selection. Only
    // background branches can share a track when the graph gets dense.
    final tracks = List.generate(4, (_) => <_Branch>[]);
    void route(int hub, Set<int> peers, Color color, {bool incoming = false}) {
      if (peers.isEmpty) return;
      final branch = _Branch(hub, peers, color, incoming);
      final free = tracks.indexWhere((track) => track.every(branch.disjoint));
      tracks[free < 0 ? tracks.length - 1 : free].add(branch);
    }

    route(_selected, children, colors.primary);
    route(_selected, parents, colors.tertiary, incoming: true);
    branches.forEach((hub, peers) => route(hub, peers, colors.outlineVariant));

    return ListView.builder(
      key: ValueKey(plan.digest),
      shrinkWrap: widget.compact,
      padding: EdgeInsets.zero,
      itemCount: releases.length,
      itemBuilder: (context, i) {
        final release = releases[i];
        final file = release.filename;
        final selected = i == _selected;
        final status = pending.contains(file)
            ? tr('Download', '待下载')
            : tr('Verified', '已校验');
        final details = [
          file,
          release.version,
          if (parents.contains(i))
            tr('Requires $selectedName', '依赖：$selectedName'),
          if (children.contains(i))
            tr('Required by $selectedName', '依赖方：$selectedName'),
        ].join('\n');
        final caption = context.listCaptionStyle.copyWith(
          color: selected ? colors.onPrimaryContainer : colors.onSurfaceVariant,
        );
        return CustomPaint(
          painter: plan.edges.isEmpty ? null : _Connections(i, tracks),
          child: Padding(
            padding: EdgeInsets.fromLTRB(
              plan.edges.isEmpty ? 2 : _Connections.width,
              3,
              2,
              3,
            ),
            child: PressSurface(
              shape: AppShape.md,
              look: PressLook.tint,
              selected: selected,
              fill: selected
                  ? colors.primaryContainer
                  : colors.surfaceContainerHigh,
              padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
              onPressed: () {
                if (!selected) setState(() => _selected = i);
              },
              child: Semantics(
                label: '$details\n$status',
                excludeSemantics: true,
                child: Tooltip(
                  message: details,
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      Text(
                        file,
                        maxLines: 2,
                        overflow: TextOverflow.ellipsis,
                        style: AppTextStyle.subheadline
                            .of(context, emphasized: true)
                            .copyWith(
                              color: selected
                                  ? colors.onPrimaryContainer
                                  : colors.onSurface,
                            ),
                      ),
                      Wrap(
                        alignment: WrapAlignment.spaceBetween,
                        spacing: 8,
                        children: [
                          Text(
                            release.version,
                            style: caption,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                          ),
                          Text(status, style: caption),
                        ],
                      ),
                    ],
                  ),
                ),
              ),
            ),
          ),
        );
      },
    );
  }
}

class _Branch {
  _Branch(this.hub, this.peers, this.color, this.incoming)
    : first = peers.fold(hub, min),
      last = peers.fold(hub, max);

  final int hub, first, last;
  final Set<int> peers;
  final Color color;
  final bool incoming;

  bool disjoint(_Branch other) => last < other.first || first > other.last;
}

// Paint each row's slice of the tracks, including the gaps between nodes.
// This keeps the paths continuous at any text scale without measuring the list.
class _Connections extends CustomPainter {
  const _Connections(this.row, this.tracks);

  static const width = 48.0;
  final int row;
  final List<List<_Branch>> tracks;

  @override
  void paint(Canvas canvas, Size size) {
    final paint = Paint()
      ..style = PaintingStyle.stroke
      ..strokeCap = StrokeCap.round
      ..strokeJoin = StrokeJoin.round;
    const tip = width - 4;
    final inlet = size.height / 2 - 7;
    final outlet = size.height / 2 + 7;
    for (var lane = tracks.length - 1; lane >= 0; lane--) {
      final x = 5.0 + lane * 8;
      for (final branch in tracks[lane].reversed) {
        if (row < branch.first || row > branch.last) continue;
        final target = branch.incoming
            ? row == branch.hub
            : branch.peers.contains(row);
        final source = branch.incoming
            ? branch.peers.contains(row)
            : row == branch.hub;
        final first = row == branch.first;
        final last = row == branch.last;
        final top = target ? inlet : outlet;
        final bottom = source ? outlet : inlet;
        final path = Path();
        if (first) {
          path.moveTo(tip, top);
          path.lineTo(x + 7, top);
          path.quadraticBezierTo(x, top, x, top + 7);
        } else {
          path.moveTo(x, 0);
        }
        if (last) {
          path.lineTo(x, bottom - 7);
          path.quadraticBezierTo(x, bottom, x + 7, bottom);
          path.lineTo(tip, bottom);
        } else {
          path.lineTo(x, size.height);
        }
        if (target) {
          if (!first && (!last || source)) {
            path.moveTo(x, inlet);
            path.lineTo(tip, inlet);
          }
          path.moveTo(tip - 4, inlet - 4);
          path.lineTo(tip, inlet);
          path.lineTo(tip - 4, inlet + 4);
        }
        if (source && !last && (!first || target)) {
          path.moveTo(x, outlet);
          path.lineTo(tip, outlet);
        }
        paint.color = branch.color;
        paint.strokeWidth = 1.8;
        canvas.drawPath(path, paint);
        if (source) canvas.drawCircle(Offset(tip, outlet), 1.6, paint);
      }
    }
  }

  @override
  bool shouldRepaint(_Connections oldDelegate) =>
      row != oldDelegate.row || tracks != oldDelegate.tracks;
}
