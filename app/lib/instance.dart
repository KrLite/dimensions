import 'src/rust/api.dart';
import 'strings.dart';

extension InstanceLoader on Instance {
  String get loaderLabel {
    final label = loader == 'Vanilla' ? tr('Vanilla', '原版') : loader;
    final revision = loaderVersion;
    return revision == null || revision.isEmpty ? label : '$label $revision';
  }

  bool get supportsFabricRepair =>
      loader == 'Fabric' && loaderVersion == '0.20.1';
  bool get supportsMods =>
      supportsFabricRepair ||
      (loader == 'NeoForge' &&
          version == '26.3' &&
          loaderVersion == '26.3.0.119');
}
