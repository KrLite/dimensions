import 'pending_writes.dart';
import 'src/rust/api.dart';
import 'strings.dart';

typedef ConfirmWorldLaunch = Future<bool> Function(
  String title,
  String message,
  String action,
);
typedef ResolveWorldTarget = Future<WorldTarget> Function(
  String id,
  String? instanceId,
);
typedef CopyWorldTarget = Future<WorldTarget> Function(
  String id,
  String instanceId,
  String trial,
);

final class WorldLaunch {
  const WorldLaunch({
    required this.row,
    required this.target,
    required this.title,
  });

  final Instance row;
  final WorldTarget target;
  final String title;
}

Future<WorldLaunch?> resolveWorldLaunch({
  required bool preview,
  required String id,
  required String name,
  String? instanceId,
  required Instance Function(String id) targetRow,
  required ConfirmWorldLaunch confirm,
  bool Function()? active,
  Future<void> Function()? onCopied,
  ResolveWorldTarget? resolve,
  CopyWorldTarget? copy,
}) async {
  final resolver =
      resolve ??
      (worldId, selected) => resolveLibraryWorld(
        preview: preview,
        id: worldId,
        instanceId: selected,
      );
  final copier =
      copy ??
      (worldId, selected, trial) => copyLibraryWorld(
        preview: preview,
        id: worldId,
        instanceId: selected,
        trial: trial,
      );

  var target = await resolver(id, instanceId);
  if (!(active?.call() ?? true)) return null;
  var row = targetRow(target.instanceId);
  var menuOnly = target.menuOnly == true;
  if (target.requiresCopy || menuOnly) {
    final accepted = await confirm(
      target.requiresCopy
          ? t.resources.confirmOpenCopy
          : t.resources.confirmOpenGame,
      [
        if (target.requiresCopy)
          t.resources.copyWorldNotice(world: name, instance: row.name),
        if (menuOnly) t.resources.chooseWorldInGame,
      ].join('\n'),
      target.requiresCopy ? t.resources.copyAndPlay : t.resources.launch,
    );
    if (!accepted || !(active?.call() ?? true)) return null;
  }
  if (target.requiresCopy) {
    final trial = target.trial;
    if (trial == null) {
      throw StateError('Missing world trial evidence');
    }
    target = await pendingWrites.run(() => copier(id, row.id, trial));
    await onCopied?.call();
    if (!(active?.call() ?? true)) return null;
    row = targetRow(target.instanceId);
    menuOnly = target.menuOnly == true;
  }
  if (!(active?.call() ?? true)) return null;
  return WorldLaunch(
    row: row,
    target: target,
    title: menuOnly ? t.common.mainMenu : name,
  );
}
