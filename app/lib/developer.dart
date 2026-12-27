part of 'main.dart';

typedef _ClientLaunch = ({int count, int memory, String? server});

class _ClientSettings {
  _ClientSettings(this.count, String memory, [String? port])
    : memory = _number(memory, 1024, 8192),
      joinServer = port != null,
      port = port == null ? null : _number(port, 1, 65535);

  final int count;
  final int? memory;
  final bool joinServer;
  final int? port;

  static final _digits = RegExp(r'^[0-9]+$');

  static int? _number(String text, int min, int max) {
    if (!_digits.hasMatch(text)) return null;
    final value = int.tryParse(text, radix: 10);
    return value != null && value >= min && value <= max ? value : null;
  }

  int? get total => memory == null ? null : count * memory!;

  bool exceeds(int physical) => physical > 0 && (total ?? 0) > physical;

  bool get valid =>
      count >= 2 &&
      count <= 4 &&
      memory != null &&
      (!joinServer || port != null);

  _ClientLaunch? get launch {
    if (!valid) return null;
    return (
      count: count,
      memory: memory!,
      server: joinServer ? 'localhost:$port' : null,
    );
  }
}

bool _testClientSettings() {
  assert(
    _ClientSettings(2, '2048').launch == (count: 2, memory: 2048, server: null),
  );
  final pair = _ClientSettings(2, '1024', '1');
  assert(pair.launch == (count: 2, memory: 1024, server: 'localhost:1'));
  assert(pair.total == 2048 && !pair.exceeds(0) && !pair.exceeds(2048));
  final four = _ClientSettings(4, '8192', '65535');
  assert(four.launch == (count: 4, memory: 8192, server: 'localhost:65535'));
  assert(four.total == 32768 && four.exceeds(32767));
  assert(
    _ClientSettings(3, '1536', '025565').launch?.server == 'localhost:25565',
  );
  for (final count in [1, 5]) {
    assert(_ClientSettings(count, '2048').launch == null);
    assert(_ClientSettings(count, '2048', '25565').launch == null);
  }
  for (final memory in ['1023', '8193', '1.5', '']) {
    assert(_ClientSettings(2, memory).launch == null);
    assert(_ClientSettings(2, memory, '25565').launch == null);
  }
  for (final port in ['', '0', '65536', '-1', '0xff', 'example.org:25565']) {
    assert(_ClientSettings(2, '2048', port).launch == null);
  }
  return true;
}

Future<_ClientLaunch?> _showDeveloper(
  BuildContext context,
  Instance row,
  Profile? account,
) async {
  assert(_testClientSettings());
  final physical = await physicalMemoryMb();
  if (!context.mounted) return null;
  var count = 2;
  final initialMemory = row.memoryMb.clamp(1024, 8192).toString();
  var memory = initialMemory;
  var joinServer = false;
  var port = '25565';
  Future<bool>? checking;
  var unavailable = false;

  _ClientSettings current() =>
      _ClientSettings(count, memory, joinServer ? port : null);
  return showFloatingDialog<_ClientLaunch>(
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
          title: tr('Developer Session', '开发会话'),
          hasFields: true,
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context),
              child: Text(tr('Cancel', '取消')),
            ),
            TextButton(
              key: ValueKey(valid),
              onPressed: valid ? submit : null,
              child: checking != null
                  ? ActivityIndicator(
                      size: 18,
                      semanticLabel: tr('Checking server', '正在检查服务器'),
                    )
                  : Text(
                      account == null
                          ? tr('Launch Demo', '启动试玩')
                          : tr('Launch Offline', '离线启动'),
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
                  for (final n in [2, 3, 4]) (n, tr('$n clients', '$n 个客户端')),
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
                  prefixText: tr('Memory per client', '每个客户端内存'),
                  suffixText: ' MB',
                  errorText: total == null
                      ? tr('Enter 1024–8192 MB.', '请输入 1024–8192 MB。')
                      : null,
                ),
                onChanged: (value) => change(() => memory = value),
                onEditingComplete: submit,
              ),
              if (total != null)
                Semantics(
                  liveRegion: true,
                  child: Text(
                    warning
                        ? tr(
                            '$total MB total exceeds $physical MB of physical memory.',
                            '共 $total MB，超过了本机的 $physical MB 物理内存。',
                          )
                        : tr('$total MB total', '共 $total MB'),
                    textAlign: TextAlign.center,
                    style: warning
                        ? TextStyle(color: context.colorScheme.error)
                        : null,
                  ),
                ),
              SegmentedControl<bool>(
                segments: [
                  (false, tr('Main menu', '主菜单')),
                  (true, tr('Local server', '本地服务器')),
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
                  label: tr('Local server port', '本地服务器端口'),
                  child: TextFormField(
                    initialValue: port,
                    autofocus: true,
                    keyboardType: TextInputType.number,
                    decoration: InputDecoration(
                      prefixText: 'localhost:',
                      errorText: settings.port == null
                          ? tr(
                              'Enter a port from 1 to 65535.',
                              '请输入 1 到 65535 之间的端口号。',
                            )
                          : unavailable
                          ? tr('Local server unavailable.', '本地服务器不可用。')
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
                      ? tr(
                          'No account selected. All clients use Player, so a LAN world may accept only one.',
                          '未选择账户。客户端共用名称 Player，同一局域网世界可能只允许一个加入。',
                        )
                      : tr(
                          'Each client uses a different local name. The server must accept offline players.',
                          '每个客户端使用独立的本地玩家名。服务器需允许离线玩家加入。',
                        ),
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
