///
/// Generated file. Do not edit.
///
// coverage:ignore-file
// ignore_for_file: type=lint, unused_import

import 'package:flutter/widgets.dart';
import 'package:intl/intl.dart';
import 'package:slang/generated.dart';

import 'strings.g.dart';

// Path: <root>
class TranslationsZh
    with BaseTranslations<AppLocale, Translations>
    implements Translations {
  /// You can call this constructor and build your own translation instance of this locale.
  /// Constructing via the enum [AppLocale.build] is preferred.
  TranslationsZh({
    Map<String, Node>? overrides,
    PluralResolver? cardinalResolver,
    PluralResolver? ordinalResolver,
    TranslationMetadata<AppLocale, Translations>? meta,
  }) : assert(
         overrides == null,
         'Set "translation_overrides: true" in order to enable this feature.',
       ),
       _meta =
           meta ??
           TranslationMetadata(
             locale: AppLocale.zh,
             overrides: overrides ?? {},
             cardinalResolver: cardinalResolver,
             ordinalResolver: ordinalResolver,
           );

  /// Metadata for the translations of <zh>.
  final TranslationMetadata<AppLocale, Translations> _meta;
  @override
  TranslationMetadata<AppLocale, Translations> get $meta => _meta;

  late final TranslationsZh _root = this; // ignore: unused_field

  @override
  TranslationsZh $copyWith({
    TranslationMetadata<AppLocale, Translations>? meta,
  }) => TranslationsZh(meta: meta ?? this.$meta);

  // Translations
  @override
  late final _Translations$accounts$zh accounts = _Translations$accounts$zh._(
    _root,
  );
  @override
  late final _Translations$app$zh app = _Translations$app$zh._(_root);
  @override
  late final _Translations$branches$zh branches = _Translations$branches$zh._(
    _root,
  );
  @override
  late final _Translations$common$zh common = _Translations$common$zh._(_root);
  @override
  late final _Translations$creation$zh creation = _Translations$creation$zh._(
    _root,
  );
  @override
  late final _Translations$dependencies$zh dependencies =
      _Translations$dependencies$zh._(_root);
  @override
  late final _Translations$diagnostics$zh diagnostics =
      _Translations$diagnostics$zh._(_root);
  @override
  late final _Translations$gallery$zh gallery = _Translations$gallery$zh._(
    _root,
  );
  @override
  late final _Translations$home$zh home = _Translations$home$zh._(_root);
  @override
  late final _Translations$instances$zh instances =
      _Translations$instances$zh._(_root);
  @override
  late final _Translations$library$zh library = _Translations$library$zh._(
    _root,
  );
  @override
  late final _Translations$logs$zh logs = _Translations$logs$zh._(_root);
  @override
  late final _Translations$modpacks$zh modpacks = _Translations$modpacks$zh._(
    _root,
  );
  @override
  late final _Translations$mods$zh mods = _Translations$mods$zh._(_root);
  @override
  late final _Translations$navigation$zh navigation =
      _Translations$navigation$zh._(_root);
  @override
  late final _Translations$preferences$zh preferences =
      _Translations$preferences$zh._(_root);
  @override
  late final _Translations$projects$zh projects = _Translations$projects$zh._(
    _root,
  );
  @override
  late final _Translations$resourcePacks$zh resourcePacks =
      _Translations$resourcePacks$zh._(_root);
  @override
  late final _Translations$resources$zh resources =
      _Translations$resources$zh._(_root);
  @override
  late final _Translations$sessions$zh sessions = _Translations$sessions$zh._(
    _root,
  );
  @override
  late final _Translations$skins$zh skins = _Translations$skins$zh._(_root);
  @override
  late final _Translations$transfers$zh transfers =
      _Translations$transfers$zh._(_root);
  @override
  late final _Translations$versions$zh versions = _Translations$versions$zh._(
    _root,
  );
  @override
  late final _Translations$worlds$zh worlds = _Translations$worlds$zh._(_root);
}

// Path: accounts
class _Translations$accounts$zh implements Translations$accounts$en {
  _Translations$accounts$zh._(this._root);

  final TranslationsZh _root; // ignore: unused_field

  // Translations
  @override
  String get addAccount => '添加账户';
  @override
  String get cancelSignIn => '取消登录';
  @override
  String get changeSkin => '更换皮肤';
  @override
  String get continueInYourBrowser => '请在浏览器中继续';
  @override
  String get offlineAccount => '离线账户';
  @override
  String get removeAccount => '移除账户';
  @override
  String get signInWithMicrosoft => '使用 Microsoft 账户登录';
  @override
  String get signOut => '退出登录';
}

// Path: app
class _Translations$app$zh implements Translations$app$en {
  _Translations$app$zh._(this._root);

  final TranslationsZh _root; // ignore: unused_field

  // Translations
  @override
  String get add => '添加';
  @override
  String closeActiveSession({required String instance}) =>
      '请先关闭「${instance}」的当前会话。';
  @override
  String get confirmQuit => '退出 Dimensions？';
  @override
  String get dimensionsPreview => 'Dimensions 预览版';
  @override
  String get duplicateOfflinePlayer => '该离线玩家已存在。';
  @override
  String get gameWillKeepRunning => 'Minecraft 将继续运行。';
  @override
  String get gradleWillStop => '当前 Gradle 任务将停止。';
  @override
  String instanceVerified({required String instance}) => '${instance} 已验证';
  @override
  String get invalidPlayerName => '请输入 3–16 个英文字母、数字或下划线。';
  @override
  String get ok => '好';
  @override
  String get operationInterrupted => '当前操作将中断。';
  @override
  String get play => '启动';
  @override
  String get playerName => '玩家名';
  @override
  String get quit => '退出';
  @override
  String get savingChanges => '正在保存更改';
  @override
  String get switchAccountToResume => '请切换回原账户再继续。';
  @override
  String get switchAccountToRetry => '请切换回原账户再重试。';
  @override
  String get waitForLaunch => '请等待当前游戏完成启动准备。';
  @override
  String get waitForTheCurrentOperationToFinishBeforeQuitting =>
      '请等当前操作完成后再退出。';
}

// Path: branches
class _Translations$branches$zh implements Translations$branches$en {
  _Translations$branches$zh._(this._root);

  final TranslationsZh _root; // ignore: unused_field

  // Translations
  @override
  String get create => '创建分支…';
  @override
  String get title => '创建分支';
  @override
  String get family => '查看分支…';
  @override
  String get source => '来源';
  @override
  String get siblings => '同源分支';
  @override
  String get children => '从此实例创建的分支';
  @override
  String get compare => '创建以来的变化';
  @override
  String get comparing => '正在比较文件…';
  @override
  String get unverified => '无法核实分支差异。';
  @override
  String get unchanged => '创建后没有变化。';
  @override
  String get pending => '待应用的 Mod 暂不计入差异。';
  @override
  String get configs => '配置文件';
  @override
  String get added => '新增';
  @override
  String get removed => '移除';
  @override
  String get changed => '修改';
  @override
  String get enabled => '启用';
  @override
  String get disabled => '禁用';
  @override
  String get goBack => '返回来源';
  @override
  String get unavailable => '来源不可用';
  @override
  String name({required String source}) => '${source} 的分支';
  @override
  String get copy => '将所选存档复制为独立副本';
  @override
  String get trial => '试验副本';
  @override
  String size({required String size}) => '预计占用：${size}';
  @override
  String get loading => '正在检查来源…';
  @override
  String get missing => '分支创建结束，但未收到结果。';
}

// Path: common
class _Translations$common$zh implements Translations$common$en {
  _Translations$common$zh._(this._root);

  final TranslationsZh _root; // ignore: unused_field

  // Translations
  @override
  String get addOfflineAccount => '添加离线账户';
  @override
  String get allInstances => '全部实例';
  @override
  String get back => '返回';
  @override
  String get cancel => '取消';
  @override
  String get cancelling => '正在取消…';
  @override
  String get chooseJdk => '选择 JDK';
  @override
  String get clearSearch => '清除搜索内容';
  @override
  String get close => '关闭';
  @override
  String get copy => '复制';
  @override
  String get custom => '自定义';
  @override
  String get cut => '剪切';
  @override
  String get details => '详情';
  @override
  String get dialog => '对话框';
  @override
  String goToLine({required int line}) => '跳至第 ${line} 行';
  @override
  String get hidePassword => '隐藏密码';
  @override
  String get install => '安装';
  @override
  String get instanceDetails => '实例信息';
  @override
  String get instanceName => '实例名称';
  @override
  String get invalidPort => '请输入 1 到 65535 之间的端口号。';
  @override
  String get join => '加入';
  @override
  String get listSeparator => '，';
  @override
  String get loadingVersions => '正在加载版本';
  @override
  String get logReadFailed => '无法读取日志。';
  @override
  String get mainMenu => '主菜单';
  @override
  String get more => '更多';
  @override
  String get newInstance => '新建实例';
  @override
  String get noInstances => '还没有实例';
  @override
  String get noSearchResults => '没有搜索结果';
  @override
  String get noSessionLogYet => '还没有运行日志';
  @override
  String get offline => '离线';
  @override
  String get openFolder => '打开文件夹';
  @override
  String get paste => '粘贴';
  @override
  String get pause => '暂停';
  @override
  String get refresh => '刷新';
  @override
  String get remove => '移除';
  @override
  String get reset => '重置';
  @override
  String get restore => '恢复';
  @override
  String get retry => '重试';
  @override
  String get save => '保存';
  @override
  String get screenshots => '游戏截图';
  @override
  String get search => '搜索';
  @override
  String get select => '选择';
  @override
  String get selectAll => '全选';
  @override
  String get settings => '设置';
  @override
  String get showLess => '收起';
  @override
  String get showMore => '显示更多';
  @override
  String get showPassword => '显示密码';
  @override
  String get signIn => '登录';
  @override
  String get sort => '排序';
  @override
  String stepProgress({
    required int number,
    required int count,
    required String label,
  }) => '第 ${number} 步，共 ${count} 步，${label}';
  @override
  String get submit => '提交';
  @override
  String get vanilla => '原版';
  @override
  String get world => '世界';
}

// Path: creation
class _Translations$creation$zh implements Translations$creation$en {
  _Translations$creation$zh._(this._root);

  final TranslationsZh _root; // ignore: unused_field

  // Translations
  @override
  String get create => '创建';
  @override
  String get creating => '正在创建…';
  @override
  String loaderVersion({required String loader}) => '${loader} 版本';
  @override
  String get minecraftVersion => 'Minecraft 版本';
  @override
  String get modLoader => '模组加载器';
  @override
  String get next => '下一步';
  @override
  String noCompatibleVersions({required String type}) => '没有兼容的 ${type} 版本';
  @override
  String noLiteLoaderBuilds({required String version}) =>
      'Minecraft ${version} 暂无可用的 LiteLoader 版本。';
  @override
  String get noMatchingVersions => '没有匹配的版本';
  @override
  String get noSupportedVersions => '没有支持的 Minecraft 版本';
  @override
  String searchLoaderVersions({required String loader}) => '搜索 ${loader} 版本';
  @override
  String get searchMinecraftVersions => '搜索 Minecraft 版本';
  @override
  String get unsupported => '不支持';
}

// Path: dependencies
class _Translations$dependencies$zh implements Translations$dependencies$en {
  _Translations$dependencies$zh._(this._root);

  final TranslationsZh _root; // ignore: unused_field

  // Translations
  @override
  String get fileVerified => '已校验';
  @override
  String get noFilesToInstall => '没有需要安装的文件';
  @override
  String get pendingDownload => '待下载';
  @override
  String requiredByFile({required String file}) => '依赖方：${file}';
  @override
  String requiresFile({required String file}) => '依赖：${file}';
}

// Path: diagnostics
class _Translations$diagnostics$zh implements Translations$diagnostics$en {
  _Translations$diagnostics$zh._(this._root);

  final TranslationsZh _root; // ignore: unused_field

  // Translations
  @override
  String get diskFull => '游戏所在磁盘的空间不足。请清理磁盘后重试。';
  @override
  String get javaIncompatible => '请选择与当前 Minecraft 版本及模组兼容的 Java 版本。';
  @override
  String get memoryReservation => 'Java 无法预留内存。请降低实例内存上限，并关闭其他应用。';
  @override
  String get outOfMemory => 'Minecraft 内存不足。请提高实例内存上限，或停用内存占用较高的模组。';
  @override
  String get shutdownStall => 'Minecraft 在退出时卡住了。请先保存并退回标题界面，再选择退出游戏。';
  @override
  String get graphics => 'OpenGL 启动失败。请更新显卡驱动或使用兼容的显卡。';
  @override
  String get mixin => '模组无法应用 Mixin。请检查报错的模组是否与当前 Minecraft 版本及其他模组兼容。';
  @override
  String get modConflict => '请安装缺少的依赖，或移除相互冲突的模组。';
  @override
  String get modLoad => '模组加载失败。请更新或停用错误信息中提到的模组。';
}

// Path: gallery
class _Translations$gallery$zh implements Translations$gallery$en {
  _Translations$gallery$zh._(this._root);

  final TranslationsZh _root; // ignore: unused_field

  // Translations
  @override
  String get folderOpenFailed => '无法打开文件夹';
  @override
  String get loadingScreenshot => '正在读取截图';
  @override
  String get loadingScreenshots => '正在读取截图';
  @override
  String get nextScreenshot => '下一张';
  @override
  String get noScreenshotsYet => '暂无截图';
  @override
  String get previousScreenshot => '上一张';
  @override
  String get saving => '正在保存…';
  @override
  String get screenshotLoadFailed => '无法读取截图';
  @override
  String get setAsCover => '设为封面';
}

// Path: home
class _Translations$home$zh implements Translations$home$en {
  _Translations$home$zh._(this._root);

  final TranslationsZh _root; // ignore: unused_field

  // Translations
  @override
  String get editInstance => '编辑实例';
  @override
  String continueWorld({required String name}) => '继续游玩「${name}」';
  @override
  String joinServer({required String name}) => '加入「${name}」';
  @override
  String get nextInstances => '下一组实例';
  @override
  String get previousInstances => '上一组实例';
  @override
  String get recentlyPlayed => '最近游玩';
}

// Path: instances
class _Translations$instances$zh implements Translations$instances$en {
  _Translations$instances$zh._(this._root);

  final TranslationsZh _root; // ignore: unused_field

  // Translations
  @override
  String get chooseGroup => '选择分组';
  @override
  String get optionalGroup => '分组（可选）';
  @override
  String get previous => '上一步';
  @override
  String get blocks => '方块';
  @override
  String get items => '物品';
  @override
  String get animals => '动物';
  @override
  String get importIcon => '导入图标';
  @override
  String get invalidIcon =>
      '请选择不超过 16 MB、尺寸在 4096 × 4096 以内的 PNG、JPEG 或 WebP 图片。';
  @override
  Map<String, String> get blockNames => {
    'grass': '草方块',
    'stone': '石头',
    'dirt': '泥土',
    'oak_log': '橡木原木',
    'bricks': '红砖块',
    'bookshelf': '书架',
    'pumpkin': '雕刻南瓜',
    'tnt': 'TNT',
    'obsidian': '黑曜石',
    'netherrack': '下界岩',
    'diamond_block': '钻石块',
    'end_stone': '末地石',
    'redstone_lamp': '红石灯',
    'emerald_block': '绿宝石块',
    'command_block': '命令方块',
    'quartz_block': '石英块',
    'hay_block': '干草捆',
    'packed_ice': '浮冰',
    'prismarine': '海晶石',
    'sea_lantern': '海晶灯',
    'purpur_block': '紫珀块',
    'magma_block': '岩浆块',
    'observer': '侦测器',
    'concrete': '黄色混凝土',
    'blue_ice': '蓝冰',
    'barrel': '木桶',
    'bee_nest': '蜂巢',
    'honey_block': '蜂蜜块',
    'ancient_debris': '远古残骸',
    'amethyst_block': '紫水晶块',
    'copper_block': '铜块',
    'deepslate': '深板岩',
    'sculk': '幽匿块',
    'cherry_log': '樱花原木',
    'crafter': '合成器',
    'copper_grate': '铜格栅',
    'pale_oak_log': '苍白橡木原木',
    'creaking_heart': '嘎枝之心',
    'sulfur': '硫黄',
    'cinnabar': '朱砂',
    'poplar_log': '杨木原木',
    'red_poplar_leaves': '红色杨树树叶',
    'chiseled_packed_ice': '雕纹浮冰',
    'chiseled_soulshale': '雕纹灵魂页岩',
  };
  @override
  Map<String, String> get itemNames => {
    'diamond': '钻石',
    'emerald': '绿宝石',
    'gold': '金锭',
    'redstone': '红石粉',
    'book': '书',
    'apple': '苹果',
    'compass': '指南针',
    'ender_pearl': '末影珍珠',
    'star': '下界之星',
    'diamond_sword': '钻石剑',
    'diamond_pickaxe': '钻石镐',
    'diamond_axe': '钻石斧',
    'diamond_chestplate': '钻石胸甲',
    'netherite_sword': '下界合金剑',
    'bow': '弓',
    'trident': '三叉戟',
    'elytra': '鞘翅',
    'totem_of_undying': '不死图腾',
    'ender_eye': '末影之眼',
    'blaze_rod': '烈焰棒',
    'golden_apple': '金苹果',
    'enchanted_book': '附魔书',
    'experience_bottle': '附魔之瓶',
    'heart_of_the_sea': '海洋之心',
    'amethyst_shard': '紫水晶碎片',
    'echo_shard': '回响碎片',
    'netherite_ingot': '下界合金锭',
    'iron_ingot': '铁锭',
    'carrot': '胡萝卜',
    'cake': '蛋糕',
    'cookie': '曲奇',
    'honey_bottle': '蜂蜜瓶',
    'firework_rocket': '烟花火箭',
    'mace': '重锤',
    'wind_charge': '风弹',
    'nautilus_shell': '鹦鹉螺壳',
  };
  @override
  Map<String, String> get animalNames => {
    'pig': '猪',
    'sheep': '绵羊',
    'cow': '牛',
    'chicken': '鸡',
    'bee': '蜜蜂',
    'panda': '熊猫',
    'baby_pig': '小猪',
    'baby_sheep': '小羊',
    'baby_cow': '小牛',
    'baby_chicken': '小鸡',
    'baby_bee': '幼年蜜蜂',
    'baby_panda': '熊猫幼崽',
  };
}

// Path: library
class _Translations$library$zh implements Translations$library$en {
  _Translations$library$zh._(this._root);

  final TranslationsZh _root; // ignore: unused_field

  // Translations
  @override
  String get recoveryBusy => '实例正在使用中';
  @override
  String get recoveryFailed => '无法读取恢复信息';
  @override
  String get recoveryRetryHint => '请等待游戏退出或安装、修复完成后重试。';
  @override
  String get addGroup => '添加分组';
  @override
  String get launchOptions => '启动方式';
  @override
  String get renameGroup => '重命名分组';
  @override
  String get deleteGroup => '删除分组';
  @override
  String get groupName => '分组名称';
  @override
  String get groupExists => '该分组名称已被使用。';
  @override
  String deleteGroupPrompt({required String name}) =>
      '删除分组“${name}”？组内实例将移至“未分组”。';
  @override
  String get archive => '归档';
  @override
  String get archiveInstance => '归档实例';
  @override
  String get archived => '已归档';
  @override
  String backupSummary({required int fileCount, required String size}) =>
      '${fileCount} 个文件（${size}）';
  @override
  String get backups => '备份';
  @override
  String get backToLibrary => '返回资源库';
  @override
  String get openLogs => '查看完整日志';
  @override
  String get openMods => '管理模组';
  @override
  String get logLines => '近期行数';
  @override
  String get logWarnings => '警告';
  @override
  String get logErrors => '错误';
  @override
  String get unpinFromHome => '取消固定到首页';
  @override
  String get trash => '实例回收站';
  @override
  String get emptyTrash => '回收站为空';
  @override
  String get moveToTrash => '移到回收站';
  @override
  String trashReview({required String name}) => '将“${name}”移到回收站？';
  @override
  String get trashNotice => '实例及其文件仍占用磁盘空间，可从回收站恢复到已归档列表。';
  @override
  String get privateWorlds => '请逐一确认随实例移入回收站的存档。';
  @override
  String independentCopies({required String name}) =>
      '独立世界会复制到“${name}”。恢复此实例时会保留这些副本。';
  @override
  String get copyIndependent => '将独立世界复制到';
  @override
  String get needDestination => '请先创建或恢复一个实例，用来存放独立世界。';
  @override
  String get restoreArchive => '恢复到已归档';
  @override
  String get chooseImage => '选取图片…';
  @override
  String get chooseInstanceFolder => '选择实例或 Minecraft 文件夹';
  @override
  String get chooseLauncherProfile => '选择启动器配置';
  @override
  String get chooseModpack => '导入整合包…';
  @override
  String get chooseServer => '加入服务器…';
  @override
  String get copySettings => '仅复制设置';
  @override
  String get copySuffix => '副本';
  @override
  String get configConflicts => '配置冲突';
  @override
  String get confirmation => '确认文本';
  @override
  String get cover => '封面';
  @override
  String get currentFile => '当前文件';
  @override
  String get coverImage => '封面图片';
  @override
  String get deselectAll => '取消全选';
  @override
  String get duplicateInstance => '完整复制实例';
  @override
  String get environmentBackups => '环境备份';
  @override
  String get environmentRecovery => '恢复与保留';
  @override
  String get environmentRecoveryDescription => '查看配置冲突、环境备份和保留文件。';
  @override
  String fileCount({required num count}) => '${count} 个文件';
  @override
  String get gameFile => '游戏写入';
  @override
  String get gameFiles => '游戏文件';
  @override
  String get gameNavigation => '在游戏菜单显示返回入口';
  @override
  String get gameNavigationUnavailable => '不可用';
  @override
  String get gameNavigationRequirements =>
      '需要 macOS 14+、Minecraft 1.21.11 和 Fabric Loader 0.20.1。';
  @override
  String get gridView => '网格视图';
  @override
  String get listView => '列表视图';
  @override
  String get ungrouped => '未分组';
  @override
  String get groupSelection => '分组…';
  @override
  String get home => '首页';
  @override
  String get hostAndPort => '主机[:端口]';
  @override
  String get importAction => '导入';
  @override
  String get importInstance => '导入实例';
  @override
  String get importInstanceFolder => '导入实例或启动器配置…';
  @override
  String get importWarning => '导入前请关闭游戏。请只导入来源可信的实例。';
  @override
  String get installOrRepair => '安装或修复';
  @override
  String get invalidHost => '请输入主机名、IPv4 或 [IPv6] 地址。';
  @override
  String get joinServer => '加入服务器';
  @override
  String get keepCurrent => '保留当前';
  @override
  String get leaveEmptyToUngroup => '留空取消分组';
  @override
  String get loadingRecovery => '正在载入恢复详情';
  @override
  String get logs => '日志';
  @override
  String get maximumMemory => '最大内存';
  @override
  String get missingFile => '不存在';
  @override
  String get mods => '模组';
  @override
  String get moveToGroup => '移至分组';
  @override
  String get noArchivedInstances => '没有已归档的实例';
  @override
  String get noMatchingInstances => '没有匹配的实例';
  @override
  String get noPacksOrShaders => '暂无资源包或光影';
  @override
  String get noRecoveryData => '没有需要处理的内容。';
  @override
  String get openPacks => '打开资源';
  @override
  String get openScreenshots => '打开截图';
  @override
  String get openWorlds => '打开存档';
  @override
  String get packs => '资源';
  @override
  String get pinToHome => '固定到首页';
  @override
  String get pinned => '已固定';
  @override
  String get play => '启动游戏';
  @override
  String get playDemo => '试玩';
  @override
  String get playOffline => '离线启动';
  @override
  String restoreConfirmation({required String confirmation}) =>
      '输入“${confirmation}”以确认。';
  @override
  String get restoreEnvironmentCopy => '恢复为新实例';
  @override
  String get restoreEnvironmentWarning => '将环境备份恢复为新的实例，不会恢复或改动存档。';
  @override
  String get retainedFiles => '保留文件';
  @override
  String get reviewRecovery => '查看';
  @override
  String get reuseSharedResources => '复用启动器的共享资源';
  @override
  String get searchInstances => '搜索实例';
  @override
  String get selectVisible => '选择可见项';
  @override
  String get serverAddress => '服务器地址';
  @override
  String get sharedGameFolder => '共用游戏目录';
  @override
  String get sharedImportWarning => '此配置与其他配置共用游戏目录，导入时可能一并复制其他配置的存档、模组和设置。';
  @override
  String get showOnHome => '在首页显示';
  @override
  String get useGameFile => '采用游戏写入';
  @override
  String get working => '正在处理…';
  @override
  String get worlds => '存档';
}

// Path: logs
class _Translations$logs$zh implements Translations$logs$en {
  _Translations$logs$zh._(this._root);

  final TranslationsZh _root; // ignore: unused_field

  // Translations
  @override
  String advice({required String advice}) => '建议：${advice}';
  @override
  String get copied => '已复制日志';
  @override
  String get copyFailed => '无法复制日志。';
  @override
  String get copyLog => '复制日志';
  @override
  String enabledVersion({required String version}) => '已启用：${version}';
  @override
  String errorOnLine({required int line}) => '第 ${line} 行出错';
  @override
  String excerptError({required int line}) => '错误：本节选第 ${line} 行';
  @override
  String get excerptTitle => 'Dimensions 运行日志（节选）';
  @override
  String get exportLog => '导出…';
  @override
  String get find => '在日志中查找';
  @override
  String get findOnModrinth => '查找依赖';
  @override
  String get findUpdate => '查找替代版本';
  @override
  String get latest => '跳至最新一行';
  @override
  String get loadingLog => '正在读取日志';
  @override
  String get logSaveFailed => '无法保存日志。';
  @override
  String get missing => '缺失';
  @override
  String nextIssue({required int index, required int count}) =>
      '下一项 ${index}/${count}';
  @override
  String get nextMatch => '下一个匹配项';
  @override
  String get pauseFollowing => '暂停跟随';
  @override
  String get previousMatch => '上一个匹配项';
  @override
  String reportedVersion({required String version}) => '日志版本：${version}';
  @override
  String get resumeLatest => '继续跟随最新日志';
  @override
  String get text => '文本';
}

// Path: modpacks
class _Translations$modpacks$zh implements Translations$modpacks$en {
  _Translations$modpacks$zh._(this._root);

  final TranslationsZh _root; // ignore: unused_field

  // Translations
  @override
  String get author => '作者';
  @override
  String get backToFilters => '返回筛选菜单';
  @override
  String get browserOpenFailed => '无法打开浏览器。';
  @override
  String get cannotImportModpack => '无法导入整合包';
  @override
  String get categories => '分类';
  @override
  String get category => '分类';
  @override
  String get chooseGameVersionFirst => '请先选择游戏版本';
  @override
  String get chooseVersion => '选择版本';
  @override
  String get alphaChannel => 'Alpha';
  @override
  String get betaChannel => 'Beta';
  @override
  String get stableChannel => '正式版';
  @override
  String get allChannels => '全部渠道';
  @override
  String get clearAllFilters => '清除所有筛选';
  @override
  String connectionTimeout({required String provider}) => '连接 ${provider} 超时。';
  @override
  String get curseForgeNotConfigured => '尚未配置 CurseForge，可导入本地 ZIP 整合包。';
  @override
  String get dismissNotice => '关闭提示';
  @override
  String get download => '下载';
  @override
  String downloadCount({required BigInt count}) => '下载 ${count} 次';
  @override
  String downloadStalled({required String provider}) =>
      '${provider} 整合包下载中断，读取文件超时。';
  @override
  String get downloading => '正在下载…';
  @override
  String get downloadingModpack => '正在下载整合包';
  @override
  String get downloads => '下载量';
  @override
  String get featured => '精选';
  @override
  String get filePickerFailed => '无法打开文件选择器。';
  @override
  String get filters => '筛选';
  @override
  String get followers => '关注人数';
  @override
  String get gameVersion => '游戏版本';
  @override
  String get gameVersions => '游戏版本';
  @override
  String get importModpack => '导入整合包';
  @override
  String get includedFiles => '内置文件';
  @override
  String installProgress({required int done, required int total}) =>
      '${done} / ${total}';
  @override
  String get installWarning => '整合包可以在你的电脑上运行代码。请只安装你信任的整合包。';
  @override
  String get installingModpack => '正在安装整合包';
  @override
  String get issues => '问题反馈';
  @override
  String get lastUpdated => '最近更新';
  @override
  String get loadMore => '加载更多';
  @override
  String get loadingDescription => '正在加载介绍';
  @override
  String get loadingFilters => '正在加载筛选项';
  @override
  String get majorVersionsOnly => '仅显示主要版本';
  @override
  String get modLoaders => '模组加载器';
  @override
  String get modpack => '整合包';
  @override
  String get name => '名称';
  @override
  String get newest => '发布时间';
  @override
  String get noMatchingModpacks => '没有匹配的整合包';
  @override
  String get noVersionsAvailable => '暂无可用版本';
  @override
  String get openAuthorPage => '打开作者主页';
  @override
  String get openModpackPage => '打开整合包主页';
  @override
  String get openSourceOnly => '仅开源';
  @override
  String get optionalFiles => '可选文件';
  @override
  String get packVersion => '整合包版本';
  @override
  String get popularity => '热门程度';
  @override
  String get projectLinks => '相关链接';
  @override
  String providerUnreachable({required String provider}) =>
      '无法连接 ${provider}，请检查网络或下载代理。';
  @override
  String get readingModpack => '正在读取整合包';
  @override
  String get releaseTypes => '发布类型';
  @override
  String get relevance => '相关度';
  @override
  String get requiredFiles => '必需文件';
  @override
  String responseTimeout({required String provider}) => '${provider} 响应超时。';
  @override
  String get retryLoadingDescription => '重新加载介绍';
  @override
  String get retryLoadingFilters => '重新加载筛选项';
  @override
  String searchModpacks({required String provider}) => '搜索 ${provider} 整合包';
  @override
  String searchingProvider({required String provider}) => '正在搜索 ${provider}';
  @override
  String sortBy({required String field}) => '按${field}排序';
  @override
  String get source => '源代码';
  @override
  String get sponsor => '赞助';
  @override
  String get other => '其他';
  @override
  String get website => '官网';
  @override
  String get playVideo => '播放视频';
  @override
  String get versionListHint => '用于筛选整合包版本';
}

// Path: mods
class _Translations$mods$zh implements Translations$mods$en {
  _Translations$mods$zh._(this._root);

  final TranslationsZh _root; // ignore: unused_field

  // Translations
  @override
  String get appliesNextLaunch => '模组更改将在下次启动时生效。';
  @override
  String get checkingChanges => '正在检查模组更改';
  @override
  String get checkingFiles => '正在检查文件';
  @override
  String get confirmDiscardChanges => '丢弃这些计划中的更改？';
  @override
  String get confirmDiscardChangesDescription => '外部文件将成为新的模组状态，计划中的更改会被移除。';
  @override
  String confirmInstall({required String project}) => '要安装 ${project} 吗？';
  @override
  String get confirmKeepChanges => '保留这些计划中的更改？';
  @override
  String get confirmKeepChangesDescription =>
      'Dimensions 会保留计划，并且只自动合并不冲突的外部更改，不会覆盖冲突。';
  @override
  String confirmReplace({required String project}) => '替换 ${project}？';
  @override
  String get confirmUndoReplacement => '撤销上次替换？';
  @override
  String get conflictsNotOverwritten => '只能自动合并不冲突的外部更改，不会覆盖冲突。';
  @override
  String get discardingPlannedChanges => '正在丢弃计划中的更改';
  @override
  String get discardPlannedChanges => '丢弃计划中的更改';
  @override
  String get dismiss => '关闭';
  @override
  String get enable => '启用';
  @override
  String enablingMod({required String mod}) => '正在启用 ${mod}';
  @override
  String get externalConflicts => 'Dimensions 外部的更改';
  @override
  String get filterMods => '筛选模组';
  @override
  String get find => '查找';
  @override
  String get importJar => '导入 JAR';
  @override
  String get importingJar => '正在导入 JAR';
  @override
  String incompatibleVersion({
    required String requirement,
    required String current,
  }) => '需要 ${requirement}，当前安装的是 ${current}。';
  @override
  String get installing => '正在安装';
  @override
  String get invalidOrIncompatibleJar => '模组文件无效或不兼容';
  @override
  String get keepingPlannedChanges => '正在保留计划中的更改';
  @override
  String get keepPlannedChanges => '保留计划中的更改';
  @override
  String get loadingMods => '正在加载模组';
  @override
  String missingRequirement({required String requirement}) =>
      '缺少：${requirement}';
  @override
  String get noMatchingMods => '没有匹配的模组';
  @override
  String get noModsInstalled => '尚未安装模组';
  @override
  String get operationFailed => '无法完成模组操作。';
  @override
  String get plannedChanges => '计划中的更改';
  @override
  String get replace => '替换';
  @override
  String get restoringMod => '正在恢复模组';
  @override
  String get review => '查看详情';
  @override
  String get searchModrinth => '搜索 Modrinth';
  @override
  String get searchingModrinth => '正在搜索 Modrinth';
  @override
  String get undoReplacement => '撤销替换…';
  @override
  String get undoReplacementDescription => '恢复原来的 JAR 文件，并移除那次替换新增的依赖。';
  @override
  String get updating => '正在更新';
}

// Path: navigation
class _Translations$navigation$zh implements Translations$navigation$en {
  _Translations$navigation$zh._(this._root);

  final TranslationsZh _root; // ignore: unused_field

  // Translations
  @override
  String get accounts => '账户';
  @override
  String get downloads => '下载';
  @override
  String get home => '主页';
  @override
  String get instanceLibrary => '资源库';
  @override
  String get liveStatus => '实时状态';
  @override
  String get noActiveSessions => '暂无活动会话';
}

// Path: preferences
class _Translations$preferences$zh implements Translations$preferences$en {
  _Translations$preferences$zh._(this._root);

  final TranslationsZh _root; // ignore: unused_field

  // Translations
  @override
  String get accent => '主题色';
  @override
  String get accentPurple => '维度紫';
  @override
  String get accentBlue => '钴蓝';
  @override
  String get accentTeal => '孔雀青';
  @override
  String get accentGreen => '翡翠绿';
  @override
  String get accentAmber => '琥珀金';
  @override
  String get accentCoral => '朱红';
  @override
  String get accentPink => '玫瑰粉';
  @override
  String get accentCustom => '自定义';
  @override
  String get hue => '色相';
  @override
  String get addJava => '添加 Java…';
  @override
  String get andesite => '安山岩';
  @override
  String get appIcon => '应用图标';
  @override
  String get appearance => '外观';
  @override
  String get automatic => '自动';
  @override
  String get bedrock => '基岩';
  @override
  String get blackWool => '黑色羊毛';
  @override
  String get blackstone => '黑石';
  @override
  String get calcite => '方解石';
  @override
  String get choose => '选择';
  @override
  String get chooseFolder => '选取文件夹…';
  @override
  String get confirmMoveGameFiles => '移动所有游戏文件？';
  @override
  String get customProxy => '自定义…';
  @override
  String get dark => '深色';
  @override
  String get darkModeAppIcon => '深色模式应用图标';
  @override
  String get defaultFolder => '默认目录';
  @override
  String get defaultFolderDescription => '默认目录';
  @override
  String get developerTools => '开发工具';
  @override
  String get diorite => '闪长岩';
  @override
  String get direct => '直连';
  @override
  String get downloadProxy => '下载代理';
  @override
  String get full => '完整';
  @override
  String get gameDirectory => '游戏目录';
  @override
  String get gameDownloads => '游戏下载';
  @override
  String get gradleTasks => 'Gradle 任务';
  @override
  String get httpOrHttpsProxy => 'HTTP 或 HTTPS 代理';
  @override
  String get iconChangeFailed => '无法更改应用图标。';
  @override
  String get javaRuntimes => 'Java 运行时';
  @override
  String get language => '语言';
  @override
  String get light => '浅色';
  @override
  String get memoryForNewInstances => '新实例默认内存';
  @override
  String get motion => '动画效果';
  @override
  String get move => '移动';
  @override
  String moveGameFilesWarning({required String label}) =>
      '请先关闭所有游戏。存档、模组和配置将移动到${label}。请选择同一磁盘。';
  @override
  String get obsidian => '黑曜石';
  @override
  String get off => '关闭';
  @override
  String get preferredSource => '优先下载源';
  @override
  String get reduced => '减弱';
  @override
  String get runtime => '游戏运行';
  @override
  String get system => '跟随系统';
  @override
  String get useCachedFilesOnly => '仅使用已缓存的文件';
  @override
  String get whiteWool => '白色羊毛';
  @override
  String wrongJavaVersion({required int expected, required int major}) =>
      '请选择 Java ${expected}。此目录包含 Java ${major}。';
}

// Path: projects
class _Translations$projects$zh implements Translations$projects$en {
  _Translations$projects$zh._(this._root);

  final TranslationsZh _root; // ignore: unused_field

  // Translations
  @override
  String get changeJdk => '切换…';
  @override
  String get chooseGradleProject => '打开 Gradle 项目…';
  @override
  String get confirmTrust => '信任此项目？';
  @override
  String get discoverTasks => '查找任务…';
  @override
  String get discoveringTasks => '正在查找任务…';
  @override
  String get discoveryFailed => '查找失败';
  @override
  String get discoveryStopped => '已停止查找';
  @override
  String get filterTasks => '筛选任务';
  @override
  String forgetProject({required String root}) => '从最近项目中移除 ${root}';
  @override
  String get loadingProjects => '正在加载项目';
  @override
  String get noMatchingTasks => '没有匹配的任务';
  @override
  String get noTasksFound => '未找到任务';
  @override
  String get openGradleProject => '打开 Gradle 项目';
  @override
  String get recentlyRun => '最近运行';
  @override
  String runTask({required String task}) => '运行 ${task}';
  @override
  String runningTask({required String task}) => '正在运行 ${task}';
  @override
  String get stop => '停止';
  @override
  String get stopping => '正在停止…';
  @override
  String get systemJdk => '系统 JDK…';
  @override
  String taskCount({required num count}) => '${count} 个任务';
  @override
  String taskFailed({required String task}) => '${task} 失败';
  @override
  String taskStopped({required String task}) => '${task} 已停止';
  @override
  String taskSucceeded({required String task}) => '${task} 已完成';
  @override
  String get trustDiscover => '信任并查找任务';
  @override
  String get trustWarning => '即使只是列出任务，Gradle 包装器和构建脚本也会在你的电脑上执行代码。';
  @override
  String get useSystemJdk => '使用系统 JDK';
}

// Path: resourcePacks
class _Translations$resourcePacks$zh implements Translations$resourcePacks$en {
  _Translations$resourcePacks$zh._(this._root);

  final TranslationsZh _root; // ignore: unused_field

  // Translations
  @override
  String get availableInGame => '游戏内可选';
  @override
  String get folder => '文件夹';
  @override
  String get hiddenFromGame => '游戏内隐藏';
  @override
  String get importZip => '导入 ZIP…';
  @override
  String get invalidPack => '格式无效';
  @override
  String get loadingPacks => '正在读取资源包和光影';
  @override
  String get noResourcePacks => '暂无资源包';
  @override
  String get noShaders => '暂无光影';
  @override
  String get resourcePacks => '资源包';
  @override
  String get shaders => '光影';
  @override
  String showNameInGame({required String name}) => '在游戏内显示 ${name}';
}

// Path: resources
class _Translations$resources$zh implements Translations$resources$en {
  _Translations$resources$zh._(this._root);

  final TranslationsZh _root; // ignore: unused_field

  // Translations
  @override
  String get account => '账户';
  @override
  String get addServer => '添加服务器';
  @override
  String automaticInstance({required String automatic}) => '自动（${automatic}）';
  @override
  String get backUpHere => '备份到此处';
  @override
  String get backUpTo => '备份到…';
  @override
  String backupSaved({required String path}) => '备份已保存至 ${path}';
  @override
  String get chooseAvailableInstance => '请选择可用的实例。';
  @override
  String get chooseBackup => '选择备份';
  @override
  String get chooseOnJoin => '加入时选择';
  @override
  String get chooseWorldInGame => '启动后请在单人游戏菜单中选择世界。';
  @override
  String get confirmOpenCopy => '打开副本？';
  @override
  String get confirmOpenGame => '打开 Minecraft？';
  @override
  String confirmRemoveServer({required String server}) => '移除「${server}」？';
  @override
  String get confirmSwitchAccount => '切换账户？';
  @override
  String get connection => '连接';
  @override
  String get copyAndPlay => '复制并启动';
  @override
  String copyWorldNotice({required String world, required String instance}) =>
      '将「${world}」复制到「${instance}」，游戏进度只会写入副本。';
  @override
  String get createInstanceFirst => '请先创建一个实例。';
  @override
  String get currentAccount => '当前账户';
  @override
  String get defaultInstance => '默认实例';
  @override
  String get edit => '编辑';
  @override
  String get editServer => '编辑服务器';
  @override
  String get foundIn => '来源实例';
  @override
  String get hostAndPort => '地址[:端口]';
  @override
  String get independentWorld => '独立世界';
  @override
  String get instance => '实例';
  @override
  String get instances => '实例';
  @override
  String get join => '加入服务器';
  @override
  String joinNamedServer({required String server}) => '加入「${server}」';
  @override
  String get joinWith => '本次使用…';
  @override
  String get launch => '启动';
  @override
  String get missingServerName => '请输入服务器名称。';
  @override
  String get noMatches => '没有匹配结果';
  @override
  String get noServers => '还没有服务器';
  @override
  String get noWorlds => '还没有世界';
  @override
  String get online => '在线';
  @override
  String get openWith => '使用其他实例打开…';
  @override
  String get play => '开始游戏';
  @override
  String get removeServerNotice => '仅从 Dimensions 移除，保留游戏中的服务器记录。';
  @override
  String get restoreBackup => '恢复备份…';
  @override
  String get restoreCopy => '恢复为副本';
  @override
  String get restoreToInstance => '恢复至实例';
  @override
  String get savedAccountUnavailable => '已保存的账户不可用，请编辑服务器或选择「本次使用」。';
  @override
  String get searchServers => '搜索服务器';
  @override
  String get searchWorlds => '搜索世界';
  @override
  String get selectAccount => '选择账户';
  @override
  String selectAccountToJoin({
    required String server,
    required String account,
  }) => '加入「${server}」需要在账户中选择 ${account}。';
  @override
  String get serverName => '服务器名称';
  @override
  String get servers => '服务器';
  @override
  String get sourceSeparator => '、';
  @override
  String get statusUnknown => '状态未知';
  @override
  String get storedIn => '所在实例';
  @override
  String get unavailable => '不可用';
  @override
  String get worlds => '世界';
}

// Path: sessions
class _Translations$sessions$zh implements Translations$sessions$en {
  _Translations$sessions$zh._(this._root);

  final TranslationsZh _root; // ignore: unused_field

  // Translations
  @override
  String get assets => '资源';
  @override
  String get checkingAssets => '正在检查资源';
  @override
  String get checkingLibraries => '正在检查依赖库';
  @override
  String get demo => '试玩';
  @override
  String get failed => '失败';
  @override
  String get libraries => '依赖库';
  @override
  String get missingFiles => '游戏文件缺失或损坏';
  @override
  String get repairFiles => '联网补齐';
  @override
  String get repairOnce => '仅本次联网补齐所需文件，完成后继续。';
  @override
  String get repairOffline => '仅本次联网补齐所需文件，完成后离线启动。';
  @override
  String get paused => '已暂停';
  @override
  String get pausing => '正在暂停…';
  @override
  String get preparing => '准备中';
  @override
  String get preparingJava => '正在准备 Java';
  @override
  String get queued => '排队中';
  @override
  String get running => '运行中';
  @override
  String get background => '后台运行中';
  @override
  String get returnUnavailable => '运行中 · 返回入口已断开';
  @override
  String get recovered => '运行中 · 会话已恢复';
  @override
  String get starting => '启动中';
  @override
  String get startingMinecraft => '正在启动 Minecraft';
  @override
  String get verifying => '验证中';
  @override
  String get verifyingAccount => '正在验证账户';
}

// Path: skins
class _Translations$skins$zh implements Translations$skins$en {
  _Translations$skins$zh._(this._root);

  final TranslationsZh _root; // ignore: unused_field

  // Translations
  @override
  String get alexThinArms => 'Alex（细手臂）';
  @override
  String get choosePng => '选取 PNG…';
  @override
  String get invalidSkin => '请选择 1 MB 以内的 64×64 或 64×32 PNG。';
  @override
  String get playerModel => '玩家模型';
  @override
  String get skin => '皮肤';
  @override
  String get steveStandardArms => 'Steve（标准手臂）';
}

// Path: transfers
class _Translations$transfers$zh implements Translations$transfers$en {
  _Translations$transfers$zh._(this._root);

  final TranslationsZh _root; // ignore: unused_field

  // Translations
  @override
  String get interrupted => '下载中断，实例尚未保存。';
  @override
  String get queued => '排队中';
  @override
  String get unconfirmed => '连接待确认';
  @override
  String get recheck => '重新检查';
  @override
  String get settlementPending => '正在保存会话结果';
  @override
  String get completed => '已安装';
  @override
  String get cancelled => '已取消';
  @override
  String get failed => '下载失败';
  @override
  String get overallProgress => '总进度';
  @override
  String get preparing => '准备下载';
  @override
  String get installing => '正在安装';
  @override
  String confirmQuitSession({required String title}) => '退出 ${title}？';
  @override
  String get gameWindowUnavailable => '暂时无法操作游戏窗口，请通过系统切换窗口。';
  @override
  String get noDownloads => '暂无下载任务';
  @override
  String get quitGame => '退出游戏';
  @override
  String remainingSize({required String remaining}) => '${remaining} 待下载';
  @override
  String get requestQuitGame => '退出游戏…';
  @override
  String get resume => '继续';
  @override
  String get saveWorldBeforeQuit => '请先在游戏内保存世界。Dimensions 将请求游戏正常退出。';
  @override
  String get showGame => '显示游戏';
  @override
  String verifiedSpeed({required String speed}) => '已校验 ${speed}/秒';
}

// Path: versions
class _Translations$versions$zh implements Translations$versions$en {
  _Translations$versions$zh._(this._root);

  final TranslationsZh _root; // ignore: unused_field

  // Translations
  @override
  String get experiments => '实验性版本';
  @override
  String get release => '正式版';
  @override
  String get snapshot => '快照';
}

// Path: worlds
class _Translations$worlds$zh implements Translations$worlds$en {
  _Translations$worlds$zh._(this._root);

  final TranslationsZh _root; // ignore: unused_field

  // Translations
  @override
  String get adventure => '冒险';
  @override
  String get backUp => '备份';
  @override
  String get backup => '备份';
  @override
  String backupCreated({required String folder}) => '已创建备份：${folder}';
  @override
  String get confirmRestoreCopy => '恢复为新副本？';
  @override
  String copiedTo({required String target, required String folder}) =>
      '已复制到 ${target}：${folder}';
  @override
  String get copyTo => '复制…';
  @override
  String get copyToInstance => '复制到实例';
  @override
  String get copying => '正在复制…';
  @override
  String get creative => '创造';
  @override
  String get easy => '简单';
  @override
  String get hard => '困难';
  @override
  String get loadingWorlds => '正在读取世界';
  @override
  String get noMatchingWorldsOrBackups => '没有匹配的世界或备份';
  @override
  String get noWorldsOrBackups => '暂无世界或备份';
  @override
  String get normal => '普通';
  @override
  String get peaceful => '和平';
  @override
  String restoreCopyNotice({required String source}) =>
      '在 ${source} 中创建独立的世界，不会更改备份或现有世界。';
  @override
  String get restoreFromBackup => '恢复…';
  @override
  String restoredAs({required String folder}) => '已恢复为 ${folder}';
  @override
  String get searchWorldsAndBackups => '搜索世界和备份';
  @override
  String get selectionChanged => '世界或实例已更改，请重新选择。';
  @override
  String sourceInstance({required String source}) => '来源：${source}';
  @override
  String get spectator => '旁观';
  @override
  String get survival => '生存';
}
