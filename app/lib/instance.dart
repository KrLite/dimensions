import 'src/rust/api.dart';
import 'strings.dart';

extension InstanceLoader on Instance {
  String get loaderLabel {
    final label = loader == 'Vanilla' ? tr('Vanilla', '原版') : loader;
    final revision = loaderVersion;
    return revision == null || revision.isEmpty ? label : '$label $revision';
  }

  bool get supportsFabricRepair => loader == 'Fabric' && loaderVersion != null;
  bool get supportsMods {
    if (loader != 'NeoForge') return supportsFabricRepair;
    final prefix = version.split('.').length == 2 ? '$version.0.' : '$version.';
    return loaderVersion?.startsWith(prefix) ?? false;
  }
}
