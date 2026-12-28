part of 'main.dart';

typedef ClientLaunch = ({int count, int memory, String? server});

extension _ClientSettings on String {
  int? get _clientMemory => _number(this, 1024, 8192);
  int? get _serverPort => _number(this, 1, 65535);

  static final _digits = RegExp(r'^[0-9]+$');

  static int? _number(String text, int min, int max) {
    if (!_digits.hasMatch(text)) return null;
    final value = int.tryParse(text, radix: 10);
    return value != null && value >= min && value <= max ? value : null;
  }
}

class DeveloperSettings {
  DeveloperSettings(this.count, String memory, [String? port])
    : memory = memory._clientMemory,
      joinServer = port != null,
      port = port?._serverPort;

  final int count;
  final int? memory;
  final bool joinServer;
  final int? port;

  int? get total => memory == null ? null : count * memory!;

  bool exceeds(int physical) => physical > 0 && (total ?? 0) > physical;

  bool get valid =>
      count >= 2 &&
      count <= 4 &&
      memory != null &&
      (!joinServer || port != null);

  ClientLaunch? get launch {
    if (!valid) return null;
    return (
      count: count,
      memory: memory!,
      server: joinServer ? 'localhost:$port' : null,
    );
  }
}

Future<ClientLaunch?> _showDeveloper(
  BuildContext context,
  Instance row,
  Profile? account,
) async {
  final physical = await physicalMemoryMb();
  if (!context.mounted) return null;
  var count = 2;
  final initialMemory = row.memoryMb.clamp(1024, 8192).toString();
  var memory = initialMemory;
  var joinServer = false;
  var port = '25565';
  Future<bool>? checking;
  var unavailable = false;

  DeveloperSettings current() =>
      DeveloperSettings(count, memory, joinServer ? port : null);
  return showFloatingDialog<ClientLaunch>(
    context: context,
    child: StatefulBuilder(
      builder: (context, setState) {
        final settings = current();
        final total = settings.total;
        final warning = settings.exceeds(physical);
        final valid = checking == null && settings.valid;

        void change(VoidCallback edit) => setState(() {
          checking = null;
          edit();
        });

        Future<void> submit() async {
          if (checking != null) return;
          final route = ModalRoute.of(context)!;
          if (!route.isCurrent) return;
          final settings = current();
          final launch = settings.launch;
          if (launch == null) return;
          if (settings.port case final port?) {
            final request = localServerReady(port);
            setState(() {
              checking = request;
              unavailable = false;
            });
            final ready = await request;
            if (!context.mounted || checking != request) return;
            if (!ready || !route.isCurrent) {
              setState(() {
                checking = null;
                unavailable = !ready;
              });
              return;
            }
          }
          Navigator.pop(context, launch);
        }

        return AlertDialog(
          title: t.developer.developerSession,
          hasFields: true,
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context),
              child: Text(t.common.cancel),
            ),
            TextButton(
              key: ValueKey(valid),
              onPressed: valid ? submit : null,
              child: checking != null
                  ? ActivityIndicator(
                      size: 18,
                      semanticLabel: t.developer.checkingServer,
                    )
                  : Text(
                      account == null
                          ? t.developer.launchDemo
                          : t.developer.launchOffline,
                    ),
            ),
          ],
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: 12,
            children: [
              SegmentedControl<int>(
                segments: [
                  for (final n in [2, 3, 4])
                    (n, t.developer.clientCount(count: n)),
                ],
                value: count,
                onChanged: (value) => change(() => count = value),
              ),
              TextFormField(
                initialValue: initialMemory,
                autofocus: !joinServer,
                keyboardType: TextInputType.number,
                textAlign: TextAlign.end,
                decoration: InputDecoration(
                  prefixText: t.developer.memoryPerClient,
                  suffixText: ' MB',
                  errorText: total == null ? t.developer.invalidMemory : null,
                ),
                onChanged: (value) => change(() => memory = value),
                onEditingComplete: submit,
              ),
              if (total != null)
                Semantics(
                  liveRegion: true,
                  child: Text(
                    warning
                        ? t.developer.memoryExceeded(
                            total: total,
                            physical: physical,
                          )
                        : t.developer.totalMemory(total: total),
                    textAlign: TextAlign.center,
                    style: warning
                        ? TextStyle(color: context.colorScheme.error)
                        : null,
                  ),
                ),
              SegmentedControl<bool>(
                segments: [
                  (false, t.common.mainMenu),
                  (true, t.developer.localServer),
                ],
                value: joinServer,
                onChanged: (value) => change(() {
                  joinServer = value;
                  unavailable = false;
                }),
              ),
              if (joinServer) ...[
                Semantics(
                  key: const ValueKey('port'),
                  label: t.developer.localServerPort,
                  child: TextFormField(
                    initialValue: port,
                    autofocus: true,
                    keyboardType: TextInputType.number,
                    decoration: InputDecoration(
                      prefixText: 'localhost:',
                      errorText: settings.port == null
                          ? t.common.invalidPort
                          : unavailable
                          ? t.developer.localServerUnavailable
                          : null,
                    ),
                    onChanged: (value) => change(() {
                      port = value;
                      unavailable = false;
                    }),
                    onEditingComplete: submit,
                  ),
                ),
                Text(
                  account == null
                      ? t.developer.sharedPlayerWarning
                      : t.developer.offlinePlayersRequired,
                  textAlign: TextAlign.center,
                ),
              ],
            ],
          ),
        );
      },
    ),
  );
}
