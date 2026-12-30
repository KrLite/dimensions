import 'src/rust/api.dart';

extension ContinueTargetPolicy on ContinueTarget {
  bool requiresAccountSelection(String? selectedAccountId) =>
      accountId != null && accountId != selectedAccountId;

  String get worldLabel => worldName ?? '';

  String get serverLabel => serverName ?? address ?? serverId ?? '';
}

Instance? homeInstance(
  List<Instance> active,
  List<Instance> recent,
  String? explicitlySelected,
  ContinueTarget? continuation,
) {
  Instance? matching(String? id) {
    if (id == null) return null;
    for (final row in active) {
      if (row.id == id) return row;
    }
    return null;
  }

  return matching(explicitlySelected) ??
      matching(continuation?.instanceId) ??
      recent.firstOrNull ??
      active.firstOrNull;
}
