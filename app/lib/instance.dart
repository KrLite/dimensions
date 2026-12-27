import 'src/rust/api.dart';
import 'strings.dart';

extension InstanceLoader on Instance {
  String get loaderLabel {
    final label = loader == 'Vanilla' ? tr('Vanilla', '原版') : loader;
    final revision = loaderVersion;
    return revision == null || revision.isEmpty ? label : '$label $revision';
  }

  bool get supportsMods => loader == 'Fabric' && loaderVersion == '0.20.1';
}
