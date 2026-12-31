///
/// Generated file. Do not edit.
///
// coverage:ignore-file
// ignore_for_file: type=lint, unused_import

part of 'strings.g.dart';

// Path: <root>
typedef TranslationsEn = Translations; // ignore: unused_element

class Translations with BaseTranslations<AppLocale, Translations> {
  /// Returns the current translations of the given [context].
  ///
  /// Usage:
  /// final t = Translations.of(context);
  static Translations of(BuildContext context) =>
      InheritedLocaleData.of<AppLocale, Translations>(context).translations;

  /// You can call this constructor and build your own translation instance of this locale.
  /// Constructing via the enum [AppLocale.build] is preferred.
  Translations({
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
             locale: AppLocale.en,
             overrides: overrides ?? {},
             cardinalResolver: cardinalResolver,
             ordinalResolver: ordinalResolver,
           );

  /// Metadata for the translations of <en>.
  final TranslationMetadata<AppLocale, Translations> _meta;
  @override
  TranslationMetadata<AppLocale, Translations> get $meta => _meta;

  late final Translations _root = this; // ignore: unused_field

  Translations $copyWith({
    TranslationMetadata<AppLocale, Translations>? meta,
  }) => Translations(meta: meta ?? this.$meta);

  // Translations
  late final Translations$accounts$en accounts = Translations$accounts$en._(
    _root,
  );
  late final Translations$app$en app = Translations$app$en._(_root);
  late final Translations$branches$en branches = Translations$branches$en._(
    _root,
  );
  late final Translations$common$en common = Translations$common$en._(_root);
  late final Translations$creation$en creation = Translations$creation$en._(
    _root,
  );
  late final Translations$dependencies$en dependencies =
      Translations$dependencies$en._(_root);
  late final Translations$diagnostics$en diagnostics =
      Translations$diagnostics$en._(_root);
  late final Translations$gallery$en gallery = Translations$gallery$en._(_root);
  late final Translations$home$en home = Translations$home$en._(_root);
  late final Translations$instances$en instances = Translations$instances$en._(
    _root,
  );
  late final Translations$library$en library = Translations$library$en._(_root);
  late final Translations$logs$en logs = Translations$logs$en._(_root);
  late final Translations$modpacks$en modpacks = Translations$modpacks$en._(
    _root,
  );
  late final Translations$mods$en mods = Translations$mods$en._(_root);
  late final Translations$navigation$en navigation =
      Translations$navigation$en._(_root);
  late final Translations$preferences$en preferences =
      Translations$preferences$en._(_root);
  late final Translations$projects$en projects = Translations$projects$en._(
    _root,
  );
  late final Translations$resourcePacks$en resourcePacks =
      Translations$resourcePacks$en._(_root);
  late final Translations$resources$en resources = Translations$resources$en._(
    _root,
  );
  late final Translations$sessions$en sessions = Translations$sessions$en._(
    _root,
  );
  late final Translations$skins$en skins = Translations$skins$en._(_root);
  late final Translations$transfers$en transfers = Translations$transfers$en._(
    _root,
  );
  late final Translations$versions$en versions = Translations$versions$en._(
    _root,
  );
  late final Translations$worlds$en worlds = Translations$worlds$en._(_root);
}

// Path: accounts
class Translations$accounts$en {
  Translations$accounts$en._(this._root);

  final Translations _root; // ignore: unused_field

  // Translations

  /// en: 'Add account'
  String get addAccount => 'Add account';

  /// en: 'Cancel sign-in'
  String get cancelSignIn => 'Cancel sign-in';

  /// en: 'Change skin'
  String get changeSkin => 'Change skin';

  /// en: 'Continue in your browser'
  String get continueInYourBrowser => 'Continue in your browser';

  /// en: 'Offline'
  String get offlineAccount => 'Offline';

  /// en: 'Remove account'
  String get removeAccount => 'Remove account';

  /// en: 'Sign in with Microsoft'
  String get signInWithMicrosoft => 'Sign in with Microsoft';

  /// en: 'Sign out'
  String get signOut => 'Sign out';
}

// Path: app
class Translations$app$en {
  Translations$app$en._(this._root);

  final Translations _root; // ignore: unused_field

  // Translations

  /// en: 'Add'
  String get add => 'Add';

  /// en: 'Close the active session for ${instance: String} first.'
  String closeActiveSession({required String instance}) =>
      'Close the active session for ${instance} first.';

  /// en: 'Quit Dimensions?'
  String get confirmQuit => 'Quit Dimensions?';

  /// en: 'Dimensions Preview'
  String get dimensionsPreview => 'Dimensions Preview';

  /// en: 'This offline player already exists.'
  String get duplicateOfflinePlayer => 'This offline player already exists.';

  /// en: 'Minecraft will keep running.'
  String get gameWillKeepRunning => 'Minecraft will keep running.';

  /// en: 'The Gradle task will stop.'
  String get gradleWillStop => 'The Gradle task will stop.';

  /// en: '${instance: String} verified'
  String instanceVerified({required String instance}) => '${instance} verified';

  /// en: 'Use 3–16 letters (A–Z), digits or underscores.'
  String get invalidPlayerName =>
      'Use 3–16 letters (A–Z), digits or underscores.';

  /// en: 'OK'
  String get ok => 'OK';

  /// en: 'This interrupts the current operation.'
  String get operationInterrupted => 'This interrupts the current operation.';

  /// en: 'Play'
  String get play => 'Play';

  /// en: 'Player name'
  String get playerName => 'Player name';

  /// en: 'Quit'
  String get quit => 'Quit';

  /// en: 'Saving changes'
  String get savingChanges => 'Saving changes';

  /// en: 'Switch back to the original account to resume.'
  String get switchAccountToResume =>
      'Switch back to the original account to resume.';

  /// en: 'Switch back to the original account to retry.'
  String get switchAccountToRetry =>
      'Switch back to the original account to retry.';

  /// en: 'Wait for the current launch to finish preparing.'
  String get waitForLaunch =>
      'Wait for the current launch to finish preparing.';

  /// en: 'Wait for the current operation to finish before quitting.'
  String get waitForTheCurrentOperationToFinishBeforeQuitting =>
      'Wait for the current operation to finish before quitting.';
}

// Path: branches
class Translations$branches$en {
  Translations$branches$en._(this._root);

  final Translations _root; // ignore: unused_field

  // Translations

  /// en: 'Create Branch…'
  String get create => 'Create Branch…';

  /// en: 'Create Branch'
  String get title => 'Create Branch';

  /// en: 'Branches…'
  String get family => 'Branches…';

  /// en: 'Source'
  String get source => 'Source';

  /// en: 'Other branches from this source'
  String get siblings => 'Other branches from this source';

  /// en: 'Branches from this instance'
  String get children => 'Branches from this instance';

  /// en: 'Changes since creation'
  String get compare => 'Changes since creation';

  /// en: 'Comparing files…'
  String get comparing => 'Comparing files…';

  /// en: 'Could not verify the branch comparison.'
  String get unverified => 'Could not verify the branch comparison.';

  /// en: 'No changes since creation.'
  String get unchanged => 'No changes since creation.';

  /// en: 'Pending Mods are not included until applied.'
  String get pending => 'Pending Mods are not included until applied.';

  /// en: 'Configuration files'
  String get configs => 'Configuration files';

  /// en: 'Added'
  String get added => 'Added';

  /// en: 'Removed'
  String get removed => 'Removed';

  /// en: 'Changed'
  String get changed => 'Changed';

  /// en: 'Enabled'
  String get enabled => 'Enabled';

  /// en: 'Disabled'
  String get disabled => 'Disabled';

  /// en: 'Return to Source'
  String get goBack => 'Return to Source';

  /// en: 'Source unavailable'
  String get unavailable => 'Source unavailable';

  /// en: '${source: String} Branch'
  String name({required String source}) => '${source} Branch';

  /// en: 'Copy selected worlds independently'
  String get copy => 'Copy selected worlds independently';

  /// en: 'Trial copy'
  String get trial => 'Trial copy';

  /// en: 'Estimated size: ${size: String}'
  String size({required String size}) => 'Estimated size: ${size}';

  /// en: 'Reviewing source…'
  String get loading => 'Reviewing source…';

  /// en: 'The branch operation ended without a result.'
  String get missing => 'The branch operation ended without a result.';
}

// Path: common
class Translations$common$en {
  Translations$common$en._(this._root);

  final Translations _root; // ignore: unused_field

  // Translations

  /// en: 'Add offline account'
  String get addOfflineAccount => 'Add offline account';

  /// en: 'All instances'
  String get allInstances => 'All instances';

  /// en: 'Back'
  String get back => 'Back';

  /// en: 'Cancel'
  String get cancel => 'Cancel';

  /// en: 'Cancelling…'
  String get cancelling => 'Cancelling…';

  /// en: 'Choose JDK'
  String get chooseJdk => 'Choose JDK';

  /// en: 'Clear search'
  String get clearSearch => 'Clear search';

  /// en: 'Close'
  String get close => 'Close';

  /// en: 'Copy'
  String get copy => 'Copy';

  /// en: 'Custom'
  String get custom => 'Custom';

  /// en: 'Cut'
  String get cut => 'Cut';

  /// en: 'Details'
  String get details => 'Details';

  /// en: 'Dialog'
  String get dialog => 'Dialog';

  /// en: 'Go to line ${line: int}'
  String goToLine({required int line}) => 'Go to line ${line}';

  /// en: 'Hide password'
  String get hidePassword => 'Hide password';

  /// en: 'Install'
  String get install => 'Install';

  /// en: 'Instance details'
  String get instanceDetails => 'Instance details';

  /// en: 'Instance name'
  String get instanceName => 'Instance name';

  /// en: 'Enter a port from 1 to 65535.'
  String get invalidPort => 'Enter a port from 1 to 65535.';

  /// en: 'Join'
  String get join => 'Join';

  /// en: ', '
  String get listSeparator => ', ';

  /// en: 'Loading versions'
  String get loadingVersions => 'Loading versions';

  /// en: 'Could not read the log.'
  String get logReadFailed => 'Could not read the log.';

  /// en: 'Main menu'
  String get mainMenu => 'Main menu';

  /// en: 'More'
  String get more => 'More';

  /// en: 'New Instance'
  String get newInstance => 'New Instance';

  /// en: 'No instances'
  String get noInstances => 'No instances';

  /// en: 'No search results'
  String get noSearchResults => 'No search results';

  /// en: 'No session log yet'
  String get noSessionLogYet => 'No session log yet';

  /// en: 'Offline'
  String get offline => 'Offline';

  /// en: 'Open Folder'
  String get openFolder => 'Open Folder';

  /// en: 'Paste'
  String get paste => 'Paste';

  /// en: 'Pause'
  String get pause => 'Pause';

  /// en: 'Refresh'
  String get refresh => 'Refresh';

  /// en: 'Remove'
  String get remove => 'Remove';

  /// en: 'Reset'
  String get reset => 'Reset';

  /// en: 'Restore'
  String get restore => 'Restore';

  /// en: 'Retry'
  String get retry => 'Retry';

  /// en: 'Save'
  String get save => 'Save';

  /// en: 'Screenshots'
  String get screenshots => 'Screenshots';

  /// en: 'Search'
  String get search => 'Search';

  /// en: 'Select'
  String get select => 'Select';

  /// en: 'Select all'
  String get selectAll => 'Select all';

  /// en: 'Settings'
  String get settings => 'Settings';

  /// en: 'Show less'
  String get showLess => 'Show less';

  /// en: 'Show more'
  String get showMore => 'Show more';

  /// en: 'Show password'
  String get showPassword => 'Show password';

  /// en: 'Sign in'
  String get signIn => 'Sign in';

  /// en: 'Sort'
  String get sort => 'Sort';

  /// en: 'Step ${number: int} of ${count: int}, ${label: String}'
  String stepProgress({
    required int number,
    required int count,
    required String label,
  }) => 'Step ${number} of ${count}, ${label}';

  /// en: 'Submit'
  String get submit => 'Submit';

  /// en: 'Vanilla'
  String get vanilla => 'Vanilla';

  /// en: 'World'
  String get world => 'World';
}

// Path: creation
class Translations$creation$en {
  Translations$creation$en._(this._root);

  final Translations _root; // ignore: unused_field

  // Translations

  /// en: 'Create'
  String get create => 'Create';

  /// en: 'Creating…'
  String get creating => 'Creating…';

  /// en: '${loader: String} version'
  String loaderVersion({required String loader}) => '${loader} version';

  /// en: 'Minecraft version'
  String get minecraftVersion => 'Minecraft version';

  /// en: 'Mod loader'
  String get modLoader => 'Mod loader';

  /// en: 'Next'
  String get next => 'Next';

  /// en: 'No compatible ${type: String} versions'
  String noCompatibleVersions({required String type}) =>
      'No compatible ${type} versions';

  /// en: 'No supported LiteLoader builds for Minecraft ${version: String}.'
  String noLiteLoaderBuilds({required String version}) =>
      'No supported LiteLoader builds for Minecraft ${version}.';

  /// en: 'No matches'
  String get noMatchingVersions => 'No matches';

  /// en: 'No supported Minecraft versions'
  String get noSupportedVersions => 'No supported Minecraft versions';

  /// en: 'Search ${loader: String} versions'
  String searchLoaderVersions({required String loader}) =>
      'Search ${loader} versions';

  /// en: 'Search Minecraft versions'
  String get searchMinecraftVersions => 'Search Minecraft versions';

  /// en: 'Unsupported'
  String get unsupported => 'Unsupported';
}

// Path: dependencies
class Translations$dependencies$en {
  Translations$dependencies$en._(this._root);

  final Translations _root; // ignore: unused_field

  // Translations

  /// en: 'Verified'
  String get fileVerified => 'Verified';

  /// en: 'No files to install'
  String get noFilesToInstall => 'No files to install';

  /// en: 'Download'
  String get pendingDownload => 'Download';

  /// en: 'Required by ${file: String}'
  String requiredByFile({required String file}) => 'Required by ${file}';

  /// en: 'Requires ${file: String}'
  String requiresFile({required String file}) => 'Requires ${file}';
}

// Path: diagnostics
class Translations$diagnostics$en {
  Translations$diagnostics$en._(this._root);

  final Translations _root; // ignore: unused_field

  // Translations

  /// en: 'Free up space on the game drive and try again.'
  String get diskFull => 'Free up space on the game drive and try again.';

  /// en: 'Use a Java version supported by Minecraft and its mods.'
  String get javaIncompatible =>
      'Use a Java version supported by Minecraft and its mods.';

  /// en: 'Java could not reserve memory. Lower the instance memory limit and close other apps.'
  String get memoryReservation =>
      'Java could not reserve memory. Lower the instance memory limit and close other apps.';

  /// en: 'Minecraft ran out of memory. Raise the instance memory limit or disable memory-intensive mods.'
  String get outOfMemory =>
      'Minecraft ran out of memory. Raise the instance memory limit or disable memory-intensive mods.';

  /// en: 'Minecraft stalled during shutdown. Save and quit to the title screen, then choose Quit Game.'
  String get shutdownStall =>
      'Minecraft stalled during shutdown. Save and quit to the title screen, then choose Quit Game.';

  /// en: 'OpenGL could not start. Update your graphics driver or use a compatible GPU.'
  String get graphics =>
      'OpenGL could not start. Update your graphics driver or use a compatible GPU.';

  /// en: 'A mod could not apply a mixin. Check that the named mod supports this Minecraft version and your other mods.'
  String get mixin =>
      'A mod could not apply a mixin. Check that the named mod supports this Minecraft version and your other mods.';

  /// en: 'Install the missing dependencies or remove conflicting mods.'
  String get modConflict =>
      'Install the missing dependencies or remove conflicting mods.';

  /// en: 'A mod failed to load. Update or disable the mod named in the error.'
  String get modLoad =>
      'A mod failed to load. Update or disable the mod named in the error.';
}

// Path: gallery
class Translations$gallery$en {
  Translations$gallery$en._(this._root);

  final Translations _root; // ignore: unused_field

  // Translations

  /// en: 'Could not open folder'
  String get folderOpenFailed => 'Could not open folder';

  /// en: 'Loading screenshot'
  String get loadingScreenshot => 'Loading screenshot';

  /// en: 'Loading screenshots'
  String get loadingScreenshots => 'Loading screenshots';

  /// en: 'Next screenshot'
  String get nextScreenshot => 'Next screenshot';

  /// en: 'No screenshots yet'
  String get noScreenshotsYet => 'No screenshots yet';

  /// en: 'Previous screenshot'
  String get previousScreenshot => 'Previous screenshot';

  /// en: 'Saving…'
  String get saving => 'Saving…';

  /// en: 'Could not load screenshot'
  String get screenshotLoadFailed => 'Could not load screenshot';

  /// en: 'Set as Cover'
  String get setAsCover => 'Set as Cover';
}

// Path: home
class Translations$home$en {
  Translations$home$en._(this._root);

  final Translations _root; // ignore: unused_field

  // Translations

  /// en: 'Edit Instance'
  String get editInstance => 'Edit Instance';

  /// en: 'Continue ${name: String}'
  String continueWorld({required String name}) => 'Continue ${name}';

  /// en: 'Join ${name: String}'
  String joinServer({required String name}) => 'Join ${name}';

  /// en: 'Next Instances'
  String get nextInstances => 'Next Instances';

  /// en: 'Previous Instances'
  String get previousInstances => 'Previous Instances';

  /// en: 'Recently Played'
  String get recentlyPlayed => 'Recently Played';
}

// Path: instances
class Translations$instances$en {
  Translations$instances$en._(this._root);

  final Translations _root; // ignore: unused_field

  // Translations

  /// en: 'Choose group'
  String get chooseGroup => 'Choose group';

  /// en: 'Group (optional)'
  String get optionalGroup => 'Group (optional)';

  /// en: 'Previous'
  String get previous => 'Previous';

  /// en: 'Blocks'
  String get blocks => 'Blocks';

  /// en: 'Items'
  String get items => 'Items';

  /// en: 'Animals'
  String get animals => 'Animals';

  /// en: 'Import icon'
  String get importIcon => 'Import icon';

  /// en: 'Choose a PNG, JPEG or WebP image up to 16 MB and 4096 × 4096 pixels.'
  String get invalidIcon =>
      'Choose a PNG, JPEG or WebP image up to 16 MB and 4096 × 4096 pixels.';

  Map<String, String> get blockNames => {
    'grass': 'Grass Block',
    'stone': 'Stone',
    'dirt': 'Dirt',
    'oak_log': 'Oak Log',
    'bricks': 'Bricks',
    'bookshelf': 'Bookshelf',
    'pumpkin': 'Carved Pumpkin',
    'tnt': 'TNT',
    'obsidian': 'Obsidian',
    'netherrack': 'Netherrack',
    'diamond_block': 'Block of Diamond',
    'end_stone': 'End Stone',
    'redstone_lamp': 'Redstone Lamp',
    'emerald_block': 'Block of Emerald',
    'command_block': 'Command Block',
    'quartz_block': 'Block of Quartz',
    'hay_block': 'Hay Bale',
    'packed_ice': 'Packed Ice',
    'prismarine': 'Prismarine',
    'sea_lantern': 'Sea Lantern',
    'purpur_block': 'Purpur Block',
    'magma_block': 'Magma Block',
    'observer': 'Observer',
    'concrete': 'Yellow Concrete',
    'blue_ice': 'Blue Ice',
    'barrel': 'Barrel',
    'bee_nest': 'Bee Nest',
    'honey_block': 'Honey Block',
    'ancient_debris': 'Ancient Debris',
    'amethyst_block': 'Block of Amethyst',
    'copper_block': 'Block of Copper',
    'deepslate': 'Deepslate',
    'sculk': 'Sculk',
    'cherry_log': 'Cherry Log',
    'crafter': 'Crafter',
    'copper_grate': 'Copper Grate',
    'pale_oak_log': 'Pale Oak Log',
    'creaking_heart': 'Creaking Heart',
    'sulfur': 'Sulfur',
    'cinnabar': 'Cinnabar',
    'poplar_log': 'Poplar Log',
    'red_poplar_leaves': 'Red Poplar Leaves',
    'chiseled_packed_ice': 'Chiseled Packed Ice',
    'chiseled_soulshale': 'Chiseled Soulshale',
  };
  Map<String, String> get itemNames => {
    'diamond': 'Diamond',
    'emerald': 'Emerald',
    'gold': 'Gold Ingot',
    'redstone': 'Redstone Dust',
    'book': 'Book',
    'apple': 'Apple',
    'compass': 'Compass',
    'ender_pearl': 'Ender Pearl',
    'star': 'Nether Star',
    'diamond_sword': 'Diamond Sword',
    'diamond_pickaxe': 'Diamond Pickaxe',
    'diamond_axe': 'Diamond Axe',
    'diamond_chestplate': 'Diamond Chestplate',
    'netherite_sword': 'Netherite Sword',
    'bow': 'Bow',
    'trident': 'Trident',
    'elytra': 'Elytra',
    'totem_of_undying': 'Totem of Undying',
    'ender_eye': 'Eye of Ender',
    'blaze_rod': 'Blaze Rod',
    'golden_apple': 'Golden Apple',
    'enchanted_book': 'Enchanted Book',
    'experience_bottle': 'Bottle o’ Enchanting',
    'heart_of_the_sea': 'Heart of the Sea',
    'amethyst_shard': 'Amethyst Shard',
    'echo_shard': 'Echo Shard',
    'netherite_ingot': 'Netherite Ingot',
    'iron_ingot': 'Iron Ingot',
    'carrot': 'Carrot',
    'cake': 'Cake',
    'cookie': 'Cookie',
    'honey_bottle': 'Honey Bottle',
    'firework_rocket': 'Firework Rocket',
    'mace': 'Mace',
    'wind_charge': 'Wind Charge',
    'nautilus_shell': 'Nautilus Shell',
  };
  Map<String, String> get animalNames => {
    'pig': 'Pig',
    'sheep': 'Sheep',
    'cow': 'Cow',
    'chicken': 'Chicken',
    'bee': 'Bee',
    'panda': 'Panda',
    'baby_pig': 'Piglet',
    'baby_sheep': 'Lamb',
    'baby_cow': 'Calf',
    'baby_chicken': 'Chick',
    'baby_bee': 'Baby Bee',
    'baby_panda': 'Panda Cub',
  };
}

// Path: library
class Translations$library$en {
  Translations$library$en._(this._root);

  final Translations _root; // ignore: unused_field

  // Translations

  /// en: 'This instance is in use'
  String get recoveryBusy => 'This instance is in use';

  /// en: 'Couldn’t load recovery details'
  String get recoveryFailed => 'Couldn’t load recovery details';

  /// en: 'Try again after the game closes or the current operation finishes.'
  String get recoveryRetryHint =>
      'Try again after the game closes or the current operation finishes.';

  /// en: 'Add Group'
  String get addGroup => 'Add Group';

  /// en: 'Launch options'
  String get launchOptions => 'Launch options';

  /// en: 'Rename Group'
  String get renameGroup => 'Rename Group';

  /// en: 'Delete Group'
  String get deleteGroup => 'Delete Group';

  /// en: 'Group name'
  String get groupName => 'Group name';

  /// en: 'This group name is already in use.'
  String get groupExists => 'This group name is already in use.';

  /// en: 'Delete “${name: String}”? Its instances will move to Ungrouped.'
  String deleteGroupPrompt({required String name}) =>
      'Delete “${name}”? Its instances will move to Ungrouped.';

  /// en: 'Archive'
  String get archive => 'Archive';

  /// en: 'Archive Instance'
  String get archiveInstance => 'Archive Instance';

  /// en: 'Archived'
  String get archived => 'Archived';

  /// en: '${fileCount: int} files (${size: String})'
  String backupSummary({required int fileCount, required String size}) =>
      '${fileCount} files (${size})';

  /// en: 'Backups'
  String get backups => 'Backups';

  /// en: 'Back to Library'
  String get backToLibrary => 'Back to Library';

  /// en: 'View Full Log'
  String get openLogs => 'View Full Log';

  /// en: 'Manage Mods'
  String get openMods => 'Manage Mods';

  /// en: 'Recent lines'
  String get logLines => 'Recent lines';

  /// en: 'Warnings'
  String get logWarnings => 'Warnings';

  /// en: 'Errors'
  String get logErrors => 'Errors';

  /// en: 'Unpin from Home'
  String get unpinFromHome => 'Unpin from Home';

  /// en: 'Could not move these instances to Archived: ${names: String}. Their files are intact. Reopen Archived to retry.'
  String archiveBlocked({required String names}) =>
      'Could not move these instances to Archived: ${names}. Their files are intact. Reopen Archived to retry.';

  /// en: 'Delete Permanently'
  String get deletePermanently => 'Delete Permanently';

  /// en: 'Permanently delete “${name: String}”?'
  String deleteReview({required String name}) =>
      'Permanently delete “${name}”?';

  /// en: 'This deletes the instance and all its files, including local backups and screenshots. This can’t be undone.'
  String get deleteNotice =>
      'This deletes the instance and all its files, including local backups and screenshots. This can’t be undone.';

  /// en: 'Select each private world to confirm its deletion.'
  String get privateWorlds =>
      'Select each private world to confirm its deletion.';

  /// en: 'Independent worlds will be copied to “${name: String}” before deletion.'
  String independentCopies({required String name}) =>
      'Independent worlds will be copied to “${name}” before deletion.';

  /// en: 'Copy independent worlds to'
  String get copyIndependent => 'Copy independent worlds to';

  /// en: 'Create or restore another instance for the independent worlds first.'
  String get needDestination =>
      'Create or restore another instance for the independent worlds first.';

  /// en: 'Choose Image…'
  String get chooseImage => 'Choose Image…';

  /// en: 'Choose Instance or Minecraft Folder'
  String get chooseInstanceFolder => 'Choose Instance or Minecraft Folder';

  /// en: 'Choose Launcher Profile'
  String get chooseLauncherProfile => 'Choose Launcher Profile';

  /// en: 'Import Modpack…'
  String get chooseModpack => 'Import Modpack…';

  /// en: 'Join Server…'
  String get chooseServer => 'Join Server…';

  /// en: 'Copy Settings'
  String get copySettings => 'Copy Settings';

  /// en: 'Copy'
  String get copySuffix => 'Copy';

  /// en: 'Config conflicts'
  String get configConflicts => 'Config conflicts';

  /// en: 'Confirmation'
  String get confirmation => 'Confirmation';

  /// en: 'Cover'
  String get cover => 'Cover';

  /// en: 'Current file'
  String get currentFile => 'Current file';

  /// en: 'Cover image'
  String get coverImage => 'Cover image';

  /// en: 'Deselect All'
  String get deselectAll => 'Deselect All';

  /// en: 'Duplicate Instance'
  String get duplicateInstance => 'Duplicate Instance';

  /// en: 'Environment backups'
  String get environmentBackups => 'Environment backups';

  /// en: 'Recovery'
  String get environmentRecovery => 'Recovery';

  /// en: 'Review config conflicts, environment backups, and retained files.'
  String get environmentRecoveryDescription =>
      'Review config conflicts, environment backups, and retained files.';

  /// en: '(one) {1 file} (other) {$count files}'
  String fileCount({required num count}) =>
      (_root.$meta.cardinalResolver ?? PluralResolvers.cardinal('en'))(
        count,
        one: '1 file',
        other: '${count} files',
      );

  /// en: 'Game result'
  String get gameFile => 'Game result';

  /// en: 'Game files'
  String get gameFiles => 'Game files';

  /// en: 'Show Return to Dimensions in game'
  String get gameNavigation => 'Show Return to Dimensions in game';

  /// en: 'Unavailable'
  String get gameNavigationUnavailable => 'Unavailable';

  /// en: 'Requires macOS 14+, Minecraft 1.21.11, and Fabric Loader 0.20.1.'
  String get gameNavigationRequirements =>
      'Requires macOS 14+, Minecraft 1.21.11, and Fabric Loader 0.20.1.';

  /// en: 'Grid view'
  String get gridView => 'Grid view';

  /// en: 'Group…'
  String get groupSelection => 'Group…';

  /// en: 'Home'
  String get home => 'Home';

  /// en: 'Host[:port]'
  String get hostAndPort => 'Host[:port]';

  /// en: 'Import'
  String get importAction => 'Import';

  /// en: 'Import Instance'
  String get importInstance => 'Import Instance';

  /// en: 'Import Instance or Profile…'
  String get importInstanceFolder => 'Import Instance or Profile…';

  /// en: 'Close the game before importing. Only import from a trusted source.'
  String get importWarning =>
      'Close the game before importing. Only import from a trusted source.';

  /// en: 'Install or Repair'
  String get installOrRepair => 'Install or Repair';

  /// en: 'Enter a host or [IPv6] address.'
  String get invalidHost => 'Enter a host or [IPv6] address.';

  /// en: 'Join Server'
  String get joinServer => 'Join Server';

  /// en: 'Keep Current'
  String get keepCurrent => 'Keep Current';

  /// en: 'Leave empty to ungroup'
  String get leaveEmptyToUngroup => 'Leave empty to ungroup';

  /// en: 'List view'
  String get listView => 'List view';

  /// en: 'Loading recovery details'
  String get loadingRecovery => 'Loading recovery details';

  /// en: 'Logs'
  String get logs => 'Logs';

  /// en: 'Maximum memory'
  String get maximumMemory => 'Maximum memory';

  /// en: 'Missing'
  String get missingFile => 'Missing';

  /// en: 'Mods'
  String get mods => 'Mods';

  /// en: 'Move to group'
  String get moveToGroup => 'Move to group';

  /// en: 'No archived instances'
  String get noArchivedInstances => 'No archived instances';

  /// en: 'No matches'
  String get noMatchingInstances => 'No matches';

  /// en: 'No resource packs or shaders'
  String get noPacksOrShaders => 'No resource packs or shaders';

  /// en: 'Nothing needs review.'
  String get noRecoveryData => 'Nothing needs review.';

  /// en: 'Open Packs'
  String get openPacks => 'Open Packs';

  /// en: 'Open Screenshots'
  String get openScreenshots => 'Open Screenshots';

  /// en: 'Open Worlds'
  String get openWorlds => 'Open Worlds';

  /// en: 'Packs'
  String get packs => 'Packs';

  /// en: 'Pin to Home'
  String get pinToHome => 'Pin to Home';

  /// en: 'Pinned'
  String get pinned => 'Pinned';

  /// en: 'Play'
  String get play => 'Play';

  /// en: 'Play Demo'
  String get playDemo => 'Play Demo';

  /// en: 'Play Offline'
  String get playOffline => 'Play Offline';

  /// en: 'Type “${confirmation: String}” to confirm.'
  String restoreConfirmation({required String confirmation}) =>
      'Type “${confirmation}” to confirm.';

  /// en: 'Restore to New Instance'
  String get restoreEnvironmentCopy => 'Restore to New Instance';

  /// en: 'This creates a new instance from the environment backup. Worlds are not restored or changed.'
  String get restoreEnvironmentWarning =>
      'This creates a new instance from the environment backup. Worlds are not restored or changed.';

  /// en: 'Retained files'
  String get retainedFiles => 'Retained files';

  /// en: 'Review'
  String get reviewRecovery => 'Review';

  /// en: 'Reuse shared launcher resources'
  String get reuseSharedResources => 'Reuse shared launcher resources';

  /// en: 'Search'
  String get searchInstances => 'Search';

  /// en: 'Select Visible'
  String get selectVisible => 'Select Visible';

  /// en: 'Server address'
  String get serverAddress => 'Server address';

  /// en: 'Shared game folder'
  String get sharedGameFolder => 'Shared game folder';

  /// en: 'This profile shares its game folder. The copy may include worlds, mods, and settings from other profiles.'
  String get sharedImportWarning =>
      'This profile shares its game folder. The copy may include worlds, mods, and settings from other profiles.';

  /// en: 'Show on Home'
  String get showOnHome => 'Show on Home';

  /// en: 'Ungrouped'
  String get ungrouped => 'Ungrouped';

  /// en: 'Use Game Result'
  String get useGameFile => 'Use Game Result';

  /// en: 'Working…'
  String get working => 'Working…';

  /// en: 'Worlds'
  String get worlds => 'Worlds';
}

// Path: logs
class Translations$logs$en {
  Translations$logs$en._(this._root);

  final Translations _root; // ignore: unused_field

  // Translations

  /// en: 'Advice: ${advice: String}'
  String advice({required String advice}) => 'Advice: ${advice}';

  /// en: 'Log copied'
  String get copied => 'Log copied';

  /// en: 'Could not copy the log.'
  String get copyFailed => 'Could not copy the log.';

  /// en: 'Copy log'
  String get copyLog => 'Copy log';

  /// en: 'Enabled: ${version: String}'
  String enabledVersion({required String version}) => 'Enabled: ${version}';

  /// en: 'Error on line ${line: int}'
  String errorOnLine({required int line}) => 'Error on line ${line}';

  /// en: 'Error: line ${line: int} of this excerpt'
  String excerptError({required int line}) =>
      'Error: line ${line} of this excerpt';

  /// en: 'Dimensions session log (excerpt)'
  String get excerptTitle => 'Dimensions session log (excerpt)';

  /// en: 'Export…'
  String get exportLog => 'Export…';

  /// en: 'Find in log'
  String get find => 'Find in log';

  /// en: 'Find on Modrinth'
  String get findOnModrinth => 'Find on Modrinth';

  /// en: 'Find Update'
  String get findUpdate => 'Find Update';

  /// en: 'Jump to latest line'
  String get latest => 'Jump to latest line';

  /// en: 'Loading log'
  String get loadingLog => 'Loading log';

  /// en: 'Could not save the log.'
  String get logSaveFailed => 'Could not save the log.';

  /// en: 'Missing'
  String get missing => 'Missing';

  /// en: 'Next ${index: int}/${count: int}'
  String nextIssue({required int index, required int count}) =>
      'Next ${index}/${count}';

  /// en: 'Next match'
  String get nextMatch => 'Next match';

  /// en: 'Pause following'
  String get pauseFollowing => 'Pause following';

  /// en: 'Previous match'
  String get previousMatch => 'Previous match';

  /// en: 'Reported: ${version: String}'
  String reportedVersion({required String version}) => 'Reported: ${version}';

  /// en: 'Resume at latest line'
  String get resumeLatest => 'Resume at latest line';

  /// en: 'Text'
  String get text => 'Text';
}

// Path: modpacks
class Translations$modpacks$en {
  Translations$modpacks$en._(this._root);

  final Translations _root; // ignore: unused_field

  // Translations

  /// en: 'Alpha'
  String get alphaChannel => 'Alpha';

  /// en: 'Beta'
  String get betaChannel => 'Beta';

  /// en: 'Release'
  String get stableChannel => 'Release';

  /// en: 'All channels'
  String get allChannels => 'All channels';

  /// en: 'Author'
  String get author => 'Author';

  /// en: 'Back to filters'
  String get backToFilters => 'Back to filters';

  /// en: 'Could not open the browser.'
  String get browserOpenFailed => 'Could not open the browser.';

  /// en: 'Cannot Import Modpack'
  String get cannotImportModpack => 'Cannot Import Modpack';

  /// en: 'Categories'
  String get categories => 'Categories';

  /// en: 'Category'
  String get category => 'Category';

  /// en: 'Choose a game version first'
  String get chooseGameVersionFirst => 'Choose a game version first';

  /// en: 'Choose Version'
  String get chooseVersion => 'Choose Version';

  /// en: 'Clear all filters'
  String get clearAllFilters => 'Clear all filters';

  /// en: 'Connection to ${provider: String} timed out.'
  String connectionTimeout({required String provider}) =>
      'Connection to ${provider} timed out.';

  /// en: 'CurseForge is not configured. You can import a local ZIP.'
  String get curseForgeNotConfigured =>
      'CurseForge is not configured. You can import a local ZIP.';

  /// en: 'Dismiss'
  String get dismissNotice => 'Dismiss';

  /// en: 'Download'
  String get download => 'Download';

  /// en: '${count: BigInt} downloads'
  String downloadCount({required BigInt count}) => '${count} downloads';

  /// en: 'The ${provider: String} modpack download stalled.'
  String downloadStalled({required String provider}) =>
      'The ${provider} modpack download stalled.';

  /// en: 'Downloading…'
  String get downloading => 'Downloading…';

  /// en: 'Downloading modpack'
  String get downloadingModpack => 'Downloading modpack';

  /// en: 'Downloads'
  String get downloads => 'Downloads';

  /// en: 'Featured'
  String get featured => 'Featured';

  /// en: 'Could not open the file picker.'
  String get filePickerFailed => 'Could not open the file picker.';

  /// en: 'Filters'
  String get filters => 'Filters';

  /// en: 'Followers'
  String get followers => 'Followers';

  /// en: 'Game version'
  String get gameVersion => 'Game version';

  /// en: 'Game versions'
  String get gameVersions => 'Game versions';

  /// en: 'Import Modpack'
  String get importModpack => 'Import Modpack';

  /// en: 'Included files'
  String get includedFiles => 'Included files';

  /// en: '${done: int} of ${total: int}'
  String installProgress({required int done, required int total}) =>
      '${done} of ${total}';

  /// en: 'Modpacks can run code on your computer. Only install packs you trust.'
  String get installWarning =>
      'Modpacks can run code on your computer. Only install packs you trust.';

  /// en: 'Installing Modpack'
  String get installingModpack => 'Installing Modpack';

  /// en: 'Issues'
  String get issues => 'Issues';

  /// en: 'Last updated'
  String get lastUpdated => 'Last updated';

  /// en: 'Load more'
  String get loadMore => 'Load more';

  /// en: 'Loading description'
  String get loadingDescription => 'Loading description';

  /// en: 'Loading filters'
  String get loadingFilters => 'Loading filters';

  /// en: 'Major versions only'
  String get majorVersionsOnly => 'Major versions only';

  /// en: 'Mod loaders'
  String get modLoaders => 'Mod loaders';

  /// en: 'Modpack'
  String get modpack => 'Modpack';

  /// en: 'Name'
  String get name => 'Name';

  /// en: 'Newest'
  String get newest => 'Newest';

  /// en: 'No matching modpacks'
  String get noMatchingModpacks => 'No matching modpacks';

  /// en: 'No versions available'
  String get noVersionsAvailable => 'No versions available';

  /// en: 'Open author page'
  String get openAuthorPage => 'Open author page';

  /// en: 'Open modpack page'
  String get openModpackPage => 'Open modpack page';

  /// en: 'Open source only'
  String get openSourceOnly => 'Open source only';

  /// en: 'Optional files'
  String get optionalFiles => 'Optional files';

  /// en: 'Pack version'
  String get packVersion => 'Pack version';

  /// en: 'Popularity'
  String get popularity => 'Popularity';

  /// en: 'Project links'
  String get projectLinks => 'Project links';

  /// en: 'Could not reach ${provider: String}. Check your network or proxy.'
  String providerUnreachable({required String provider}) =>
      'Could not reach ${provider}. Check your network or proxy.';

  /// en: 'Reading Modpack'
  String get readingModpack => 'Reading Modpack';

  /// en: 'Release types'
  String get releaseTypes => 'Release types';

  /// en: 'Relevance'
  String get relevance => 'Relevance';

  /// en: 'Required files'
  String get requiredFiles => 'Required files';

  /// en: '${provider: String} did not respond in time.'
  String responseTimeout({required String provider}) =>
      '${provider} did not respond in time.';

  /// en: 'Retry loading description'
  String get retryLoadingDescription => 'Retry loading description';

  /// en: 'Retry loading filters'
  String get retryLoadingFilters => 'Retry loading filters';

  /// en: 'Search ${provider: String} modpacks'
  String searchModpacks({required String provider}) =>
      'Search ${provider} modpacks';

  /// en: 'Searching ${provider: String}'
  String searchingProvider({required String provider}) =>
      'Searching ${provider}';

  /// en: 'Sort by ${field: String}'
  String sortBy({required String field}) => 'Sort by ${field}';

  /// en: 'Source'
  String get source => 'Source';

  /// en: 'Sponsor'
  String get sponsor => 'Sponsor';

  /// en: 'Other'
  String get other => 'Other';

  /// en: 'Website'
  String get website => 'Website';

  /// en: 'Play video'
  String get playVideo => 'Play video';

  /// en: 'Applies to the version list'
  String get versionListHint => 'Applies to the version list';
}

// Path: mods
class Translations$mods$en {
  Translations$mods$en._(this._root);

  final Translations _root; // ignore: unused_field

  // Translations

  /// en: 'Changes to mods will apply next launch.'
  String get appliesNextLaunch => 'Changes to mods will apply next launch.';

  /// en: 'Checking mod changes'
  String get checkingChanges => 'Checking mod changes';

  /// en: 'Checking files'
  String get checkingFiles => 'Checking files';

  /// en: 'Discard these planned changes?'
  String get confirmDiscardChanges => 'Discard these planned changes?';

  /// en: 'The external files become the new mod state. Your planned changes will be removed.'
  String get confirmDiscardChangesDescription =>
      'The external files become the new mod state. Your planned changes will be removed.';

  /// en: 'Install ${project: String}?'
  String confirmInstall({required String project}) => 'Install ${project}?';

  /// en: 'Keep these planned changes?'
  String get confirmKeepChanges => 'Keep these planned changes?';

  /// en: 'Dimensions will preserve the plan and merge only non-conflicting external changes. Conflicts will not be overwritten.'
  String get confirmKeepChangesDescription =>
      'Dimensions will preserve the plan and merge only non-conflicting external changes. Conflicts will not be overwritten.';

  /// en: 'Replace ${project: String}?'
  String confirmReplace({required String project}) => 'Replace ${project}?';

  /// en: 'Undo the last replacement?'
  String get confirmUndoReplacement => 'Undo the last replacement?';

  /// en: 'Only non-conflicting external changes can be merged. Conflicts will not be overwritten.'
  String get conflictsNotOverwritten =>
      'Only non-conflicting external changes can be merged. Conflicts will not be overwritten.';

  /// en: 'Discarding planned changes'
  String get discardingPlannedChanges => 'Discarding planned changes';

  /// en: 'Discard planned changes'
  String get discardPlannedChanges => 'Discard planned changes';

  /// en: 'Dismiss'
  String get dismiss => 'Dismiss';

  /// en: 'Enable'
  String get enable => 'Enable';

  /// en: 'Enabling ${mod: String}'
  String enablingMod({required String mod}) => 'Enabling ${mod}';

  /// en: 'Changed outside Dimensions'
  String get externalConflicts => 'Changed outside Dimensions';

  /// en: 'Filter mods'
  String get filterMods => 'Filter mods';

  /// en: 'Find'
  String get find => 'Find';

  /// en: 'Import JAR'
  String get importJar => 'Import JAR';

  /// en: 'Importing JAR'
  String get importingJar => 'Importing JAR';

  /// en: 'Requires ${requirement: String}, but ${current: String} is installed.'
  String incompatibleVersion({
    required String requirement,
    required String current,
  }) => 'Requires ${requirement}, but ${current} is installed.';

  /// en: 'Installing'
  String get installing => 'Installing';

  /// en: 'Invalid or incompatible JAR'
  String get invalidOrIncompatibleJar => 'Invalid or incompatible JAR';

  /// en: 'Keeping planned changes'
  String get keepingPlannedChanges => 'Keeping planned changes';

  /// en: 'Keep planned changes'
  String get keepPlannedChanges => 'Keep planned changes';

  /// en: 'Loading mods'
  String get loadingMods => 'Loading mods';

  /// en: 'Missing: ${requirement: String}'
  String missingRequirement({required String requirement}) =>
      'Missing: ${requirement}';

  /// en: 'No matching mods'
  String get noMatchingMods => 'No matching mods';

  /// en: 'No mods installed'
  String get noModsInstalled => 'No mods installed';

  /// en: 'Could not complete the mod operation.'
  String get operationFailed => 'Could not complete the mod operation.';

  /// en: 'Planned changes'
  String get plannedChanges => 'Planned changes';

  /// en: 'Replace'
  String get replace => 'Replace';

  /// en: 'Restoring mod'
  String get restoringMod => 'Restoring mod';

  /// en: 'Review'
  String get review => 'Review';

  /// en: 'Search Modrinth'
  String get searchModrinth => 'Search Modrinth';

  /// en: 'Searching Modrinth'
  String get searchingModrinth => 'Searching Modrinth';

  /// en: 'Undo Replacement…'
  String get undoReplacement => 'Undo Replacement…';

  /// en: 'Restore the previous JAR and remove dependencies added by that replacement.'
  String get undoReplacementDescription =>
      'Restore the previous JAR and remove dependencies added by that replacement.';

  /// en: 'Updating'
  String get updating => 'Updating';
}

// Path: navigation
class Translations$navigation$en {
  Translations$navigation$en._(this._root);

  final Translations _root; // ignore: unused_field

  // Translations

  /// en: 'Accounts'
  String get accounts => 'Accounts';

  /// en: 'Downloads'
  String get downloads => 'Downloads';

  /// en: 'Home'
  String get home => 'Home';

  /// en: 'Library'
  String get instanceLibrary => 'Library';

  /// en: 'Live status'
  String get liveStatus => 'Live status';

  /// en: 'No active sessions'
  String get noActiveSessions => 'No active sessions';
}

// Path: preferences
class Translations$preferences$en {
  Translations$preferences$en._(this._root);

  final Translations _root; // ignore: unused_field

  // Translations

  /// en: 'Theme color'
  String get accent => 'Theme color';

  /// en: 'Dimensions Purple'
  String get accentPurple => 'Dimensions Purple';

  /// en: 'Cobalt'
  String get accentBlue => 'Cobalt';

  /// en: 'Teal'
  String get accentTeal => 'Teal';

  /// en: 'Jade'
  String get accentGreen => 'Jade';

  /// en: 'Amber'
  String get accentAmber => 'Amber';

  /// en: 'Vermilion'
  String get accentCoral => 'Vermilion';

  /// en: 'Rose'
  String get accentPink => 'Rose';

  /// en: 'Custom'
  String get accentCustom => 'Custom';

  /// en: 'Hue'
  String get hue => 'Hue';

  /// en: 'Add Java…'
  String get addJava => 'Add Java…';

  /// en: 'Andesite'
  String get andesite => 'Andesite';

  /// en: 'App icon'
  String get appIcon => 'App icon';

  /// en: 'Appearance'
  String get appearance => 'Appearance';

  /// en: 'Automatic'
  String get automatic => 'Automatic';

  /// en: 'Bedrock'
  String get bedrock => 'Bedrock';

  /// en: 'Black Wool'
  String get blackWool => 'Black Wool';

  /// en: 'Blackstone'
  String get blackstone => 'Blackstone';

  /// en: 'Calcite'
  String get calcite => 'Calcite';

  /// en: 'Choose'
  String get choose => 'Choose';

  /// en: 'Choose folder…'
  String get chooseFolder => 'Choose folder…';

  /// en: 'Move all game files?'
  String get confirmMoveGameFiles => 'Move all game files?';

  /// en: 'Custom…'
  String get customProxy => 'Custom…';

  /// en: 'Dark'
  String get dark => 'Dark';

  /// en: 'Dark mode app icon'
  String get darkModeAppIcon => 'Dark mode app icon';

  /// en: 'Default folder'
  String get defaultFolder => 'Default folder';

  /// en: 'the default folder'
  String get defaultFolderDescription => 'the default folder';

  /// en: 'Developer tools'
  String get developerTools => 'Developer tools';

  /// en: 'Diorite'
  String get diorite => 'Diorite';

  /// en: 'Direct'
  String get direct => 'Direct';

  /// en: 'Download proxy'
  String get downloadProxy => 'Download proxy';

  /// en: 'Full'
  String get full => 'Full';

  /// en: 'Game files'
  String get gameDirectory => 'Game files';

  /// en: 'Game downloads'
  String get gameDownloads => 'Game downloads';

  /// en: 'Gradle tasks'
  String get gradleTasks => 'Gradle tasks';

  /// en: 'HTTP or HTTPS proxy'
  String get httpOrHttpsProxy => 'HTTP or HTTPS proxy';

  /// en: 'Could not change the app icon.'
  String get iconChangeFailed => 'Could not change the app icon.';

  /// en: 'Java runtimes'
  String get javaRuntimes => 'Java runtimes';

  /// en: 'Language'
  String get language => 'Language';

  /// en: 'Light'
  String get light => 'Light';

  /// en: 'Memory for new instances'
  String get memoryForNewInstances => 'Memory for new instances';

  /// en: 'Motion'
  String get motion => 'Motion';

  /// en: 'Move'
  String get move => 'Move';

  /// en: 'Close all games first. Worlds, mods and settings will move to ${label: String}. Choose the same disk.'
  String moveGameFilesWarning({required String label}) =>
      'Close all games first. Worlds, mods and settings will move to ${label}. Choose the same disk.';

  /// en: 'Obsidian'
  String get obsidian => 'Obsidian';

  /// en: 'Off'
  String get off => 'Off';

  /// en: 'Preferred source'
  String get preferredSource => 'Preferred source';

  /// en: 'Reduced'
  String get reduced => 'Reduced';

  /// en: 'Runtime'
  String get runtime => 'Runtime';

  /// en: 'System'
  String get system => 'System';

  /// en: 'Use cached files only'
  String get useCachedFilesOnly => 'Use cached files only';

  /// en: 'White Wool'
  String get whiteWool => 'White Wool';

  /// en: 'Choose Java ${expected: int}. This folder contains Java ${major: int}.'
  String wrongJavaVersion({required int expected, required int major}) =>
      'Choose Java ${expected}. This folder contains Java ${major}.';
}

// Path: projects
class Translations$projects$en {
  Translations$projects$en._(this._root);

  final Translations _root; // ignore: unused_field

  // Translations

  /// en: 'Change…'
  String get changeJdk => 'Change…';

  /// en: 'Open Gradle Project…'
  String get chooseGradleProject => 'Open Gradle Project…';

  /// en: 'Trust this project?'
  String get confirmTrust => 'Trust this project?';

  /// en: 'Discover Tasks…'
  String get discoverTasks => 'Discover Tasks…';

  /// en: 'Discovering tasks…'
  String get discoveringTasks => 'Discovering tasks…';

  /// en: 'Discovery failed'
  String get discoveryFailed => 'Discovery failed';

  /// en: 'Discovery stopped'
  String get discoveryStopped => 'Discovery stopped';

  /// en: 'Filter tasks'
  String get filterTasks => 'Filter tasks';

  /// en: 'Forget ${root: String}'
  String forgetProject({required String root}) => 'Forget ${root}';

  /// en: 'Loading projects'
  String get loadingProjects => 'Loading projects';

  /// en: 'No matches'
  String get noMatchingTasks => 'No matches';

  /// en: 'No tasks found'
  String get noTasksFound => 'No tasks found';

  /// en: 'Open Gradle Project'
  String get openGradleProject => 'Open Gradle Project';

  /// en: 'Recently run'
  String get recentlyRun => 'Recently run';

  /// en: 'Run ${task: String}'
  String runTask({required String task}) => 'Run ${task}';

  /// en: 'Running ${task: String}'
  String runningTask({required String task}) => 'Running ${task}';

  /// en: 'Stop'
  String get stop => 'Stop';

  /// en: 'Stopping…'
  String get stopping => 'Stopping…';

  /// en: 'System JDK…'
  String get systemJdk => 'System JDK…';

  /// en: '(one) {1 task} (other) {$count tasks}'
  String taskCount({required num count}) =>
      (_root.$meta.cardinalResolver ?? PluralResolvers.cardinal('en'))(
        count,
        one: '1 task',
        other: '${count} tasks',
      );

  /// en: '${task: String} failed'
  String taskFailed({required String task}) => '${task} failed';

  /// en: '${task: String} stopped'
  String taskStopped({required String task}) => '${task} stopped';

  /// en: '${task: String} succeeded'
  String taskSucceeded({required String task}) => '${task} succeeded';

  /// en: 'Trust & Discover'
  String get trustDiscover => 'Trust & Discover';

  /// en: 'The Gradle wrapper and build scripts execute code on your computer, even when listing tasks.'
  String get trustWarning =>
      'The Gradle wrapper and build scripts execute code on your computer, even when listing tasks.';

  /// en: 'Use system JDK'
  String get useSystemJdk => 'Use system JDK';
}

// Path: resourcePacks
class Translations$resourcePacks$en {
  Translations$resourcePacks$en._(this._root);

  final Translations _root; // ignore: unused_field

  // Translations

  /// en: 'Available in game'
  String get availableInGame => 'Available in game';

  /// en: 'Folder'
  String get folder => 'Folder';

  /// en: 'Hidden from game'
  String get hiddenFromGame => 'Hidden from game';

  /// en: 'Import ZIP…'
  String get importZip => 'Import ZIP…';

  /// en: 'Invalid pack'
  String get invalidPack => 'Invalid pack';

  /// en: 'Loading packs'
  String get loadingPacks => 'Loading packs';

  /// en: 'No resource packs'
  String get noResourcePacks => 'No resource packs';

  /// en: 'No shaders'
  String get noShaders => 'No shaders';

  /// en: 'Resource Packs'
  String get resourcePacks => 'Resource Packs';

  /// en: 'Shaders'
  String get shaders => 'Shaders';

  /// en: 'Show ${name: String} in game'
  String showNameInGame({required String name}) => 'Show ${name} in game';
}

// Path: resources
class Translations$resources$en {
  Translations$resources$en._(this._root);

  final Translations _root; // ignore: unused_field

  // Translations

  /// en: 'Account'
  String get account => 'Account';

  /// en: 'Add Server'
  String get addServer => 'Add Server';

  /// en: 'Automatic (${automatic: String})'
  String automaticInstance({required String automatic}) =>
      'Automatic (${automatic})';

  /// en: 'Back up here'
  String get backUpHere => 'Back up here';

  /// en: 'Back up to…'
  String get backUpTo => 'Back up to…';

  /// en: 'Backup saved to ${path: String}'
  String backupSaved({required String path}) => 'Backup saved to ${path}';

  /// en: 'Choose an available instance.'
  String get chooseAvailableInstance => 'Choose an available instance.';

  /// en: 'Choose backup'
  String get chooseBackup => 'Choose backup';

  /// en: 'Choose on join'
  String get chooseOnJoin => 'Choose on join';

  /// en: 'Choose the world from the singleplayer menu.'
  String get chooseWorldInGame =>
      'Choose the world from the singleplayer menu.';

  /// en: 'Open a copy?'
  String get confirmOpenCopy => 'Open a copy?';

  /// en: 'Open Minecraft?'
  String get confirmOpenGame => 'Open Minecraft?';

  /// en: 'Remove ${server: String}?'
  String confirmRemoveServer({required String server}) => 'Remove ${server}?';

  /// en: 'Switch account?'
  String get confirmSwitchAccount => 'Switch account?';

  /// en: 'Connection'
  String get connection => 'Connection';

  /// en: 'Copy and play'
  String get copyAndPlay => 'Copy and play';

  /// en: 'Copy ${world: String} to ${instance: String}. Changes will only affect the copy.'
  String copyWorldNotice({required String world, required String instance}) =>
      'Copy ${world} to ${instance}. Changes will only affect the copy.';

  /// en: 'Create an instance before joining.'
  String get createInstanceFirst => 'Create an instance before joining.';

  /// en: 'Current account'
  String get currentAccount => 'Current account';

  /// en: 'Default instance'
  String get defaultInstance => 'Default instance';

  /// en: 'Edit'
  String get edit => 'Edit';

  /// en: 'Edit Server'
  String get editServer => 'Edit Server';

  /// en: 'Found in'
  String get foundIn => 'Found in';

  /// en: 'Host[:port]'
  String get hostAndPort => 'Host[:port]';

  /// en: 'Independent world'
  String get independentWorld => 'Independent world';

  /// en: 'Instance'
  String get instance => 'Instance';

  /// en: 'Instances'
  String get instances => 'Instances';

  /// en: 'Join'
  String get join => 'Join';

  /// en: 'Join ${server: String}'
  String joinNamedServer({required String server}) => 'Join ${server}';

  /// en: 'Join with…'
  String get joinWith => 'Join with…';

  /// en: 'Launch'
  String get launch => 'Launch';

  /// en: 'Enter a name.'
  String get missingServerName => 'Enter a name.';

  /// en: 'No matches'
  String get noMatches => 'No matches';

  /// en: 'No servers'
  String get noServers => 'No servers';

  /// en: 'No worlds'
  String get noWorlds => 'No worlds';

  /// en: 'Online'
  String get online => 'Online';

  /// en: 'Open with…'
  String get openWith => 'Open with…';

  /// en: 'Play'
  String get play => 'Play';

  /// en: 'Only remove it from Dimensions. Minecraft server lists stay intact.'
  String get removeServerNotice =>
      'Only remove it from Dimensions. Minecraft server lists stay intact.';

  /// en: 'Restore backup…'
  String get restoreBackup => 'Restore backup…';

  /// en: 'Restore copy'
  String get restoreCopy => 'Restore copy';

  /// en: 'Restore to instance'
  String get restoreToInstance => 'Restore to instance';

  /// en: 'The saved account is unavailable. Edit this server or choose Join with…'
  String get savedAccountUnavailable =>
      'The saved account is unavailable. Edit this server or choose Join with…';

  /// en: 'Search servers'
  String get searchServers => 'Search servers';

  /// en: 'Search worlds'
  String get searchWorlds => 'Search worlds';

  /// en: 'Accounts'
  String get selectAccount => 'Accounts';

  /// en: 'Select ${account: String} in Accounts to join ${server: String}.'
  String selectAccountToJoin({
    required String account,
    required String server,
  }) => 'Select ${account} in Accounts to join ${server}.';

  /// en: 'Server name'
  String get serverName => 'Server name';

  /// en: 'Servers'
  String get servers => 'Servers';

  /// en: ', '
  String get sourceSeparator => ', ';

  /// en: 'Status unknown'
  String get statusUnknown => 'Status unknown';

  /// en: 'Stored in'
  String get storedIn => 'Stored in';

  /// en: 'Unavailable'
  String get unavailable => 'Unavailable';

  /// en: 'Worlds'
  String get worlds => 'Worlds';
}

// Path: sessions
class Translations$sessions$en {
  Translations$sessions$en._(this._root);

  final Translations _root; // ignore: unused_field

  // Translations

  /// en: 'Assets'
  String get assets => 'Assets';

  /// en: 'Checking assets'
  String get checkingAssets => 'Checking assets';

  /// en: 'Checking libraries'
  String get checkingLibraries => 'Checking libraries';

  /// en: 'Demo'
  String get demo => 'Demo';

  /// en: 'Failed'
  String get failed => 'Failed';

  /// en: 'Libraries'
  String get libraries => 'Libraries';

  /// en: 'Game files missing or damaged'
  String get missingFiles => 'Game files missing or damaged';

  /// en: 'Download files'
  String get repairFiles => 'Download files';

  /// en: 'Go online just this once to download the required files and continue.'
  String get repairOnce =>
      'Go online just this once to download the required files and continue.';

  /// en: 'Go online just this once to download the required files, then launch offline.'
  String get repairOffline =>
      'Go online just this once to download the required files, then launch offline.';

  /// en: 'Paused'
  String get paused => 'Paused';

  /// en: 'Pausing…'
  String get pausing => 'Pausing…';

  /// en: 'Preparing'
  String get preparing => 'Preparing';

  /// en: 'Preparing Java'
  String get preparingJava => 'Preparing Java';

  /// en: 'Queued'
  String get queued => 'Queued';

  /// en: 'Running'
  String get running => 'Running';

  /// en: 'Running in background'
  String get background => 'Running in background';

  /// en: 'Running · Return unavailable'
  String get returnUnavailable => 'Running · Return unavailable';

  /// en: 'Running · Recovered'
  String get recovered => 'Running · Recovered';

  /// en: 'Starting'
  String get starting => 'Starting';

  /// en: 'Starting Minecraft'
  String get startingMinecraft => 'Starting Minecraft';

  /// en: 'Verifying'
  String get verifying => 'Verifying';

  /// en: 'Verifying account'
  String get verifyingAccount => 'Verifying account';
}

// Path: skins
class Translations$skins$en {
  Translations$skins$en._(this._root);

  final Translations _root; // ignore: unused_field

  // Translations

  /// en: 'Alex (Thin Arms)'
  String get alexThinArms => 'Alex (Thin Arms)';

  /// en: 'Choose PNG…'
  String get choosePng => 'Choose PNG…';

  /// en: 'Choose a 64×64 or 64×32 PNG up to 1 MB.'
  String get invalidSkin => 'Choose a 64×64 or 64×32 PNG up to 1 MB.';

  /// en: 'Player Model'
  String get playerModel => 'Player Model';

  /// en: 'Skin'
  String get skin => 'Skin';

  /// en: 'Steve (Standard Arms)'
  String get steveStandardArms => 'Steve (Standard Arms)';
}

// Path: transfers
class Translations$transfers$en {
  Translations$transfers$en._(this._root);

  final Translations _root; // ignore: unused_field

  // Translations

  /// en: 'The download ended before the instance was saved.'
  String get interrupted => 'The download ended before the instance was saved.';

  /// en: 'Queued'
  String get queued => 'Queued';

  /// en: 'Connection unconfirmed'
  String get unconfirmed => 'Connection unconfirmed';

  /// en: 'Check again'
  String get recheck => 'Check again';

  /// en: 'Saving session results'
  String get settlementPending => 'Saving session results';

  /// en: 'Installed'
  String get completed => 'Installed';

  /// en: 'Cancelled'
  String get cancelled => 'Cancelled';

  /// en: 'Download failed'
  String get failed => 'Download failed';

  /// en: 'Overall progress'
  String get overallProgress => 'Overall progress';

  /// en: 'Preparing download'
  String get preparing => 'Preparing download';

  /// en: 'Installing'
  String get installing => 'Installing';

  /// en: 'Quit ${title: String}?'
  String confirmQuitSession({required String title}) => 'Quit ${title}?';

  /// en: 'Game window unavailable. Use the system window switcher.'
  String get gameWindowUnavailable =>
      'Game window unavailable. Use the system window switcher.';

  /// en: 'No downloads'
  String get noDownloads => 'No downloads';

  /// en: 'Quit Game'
  String get quitGame => 'Quit Game';

  /// en: '${remaining: String} left'
  String remainingSize({required String remaining}) => '${remaining} left';

  /// en: 'Quit Game…'
  String get requestQuitGame => 'Quit Game…';

  /// en: 'Resume'
  String get resume => 'Resume';

  /// en: 'Save your world first. Dimensions will ask Minecraft to quit.'
  String get saveWorldBeforeQuit =>
      'Save your world first. Dimensions will ask Minecraft to quit.';

  /// en: 'Show Game'
  String get showGame => 'Show Game';

  /// en: '${speed: String}/s verified'
  String verifiedSpeed({required String speed}) => '${speed}/s verified';
}

// Path: versions
class Translations$versions$en {
  Translations$versions$en._(this._root);

  final Translations _root; // ignore: unused_field

  // Translations

  /// en: 'Experiments'
  String get experiments => 'Experiments';

  /// en: 'Release'
  String get release => 'Release';

  /// en: 'Snapshot'
  String get snapshot => 'Snapshot';
}

// Path: worlds
class Translations$worlds$en {
  Translations$worlds$en._(this._root);

  final Translations _root; // ignore: unused_field

  // Translations

  /// en: 'Adventure'
  String get adventure => 'Adventure';

  /// en: 'Back Up'
  String get backUp => 'Back Up';

  /// en: 'Backup'
  String get backup => 'Backup';

  /// en: 'Backup created: ${folder: String}'
  String backupCreated({required String folder}) => 'Backup created: ${folder}';

  /// en: 'Restore as New Copy?'
  String get confirmRestoreCopy => 'Restore as New Copy?';

  /// en: 'Copied to ${target: String}: ${folder: String}'
  String copiedTo({required String target, required String folder}) =>
      'Copied to ${target}: ${folder}';

  /// en: 'Copy…'
  String get copyTo => 'Copy…';

  /// en: 'Copy to Instance'
  String get copyToInstance => 'Copy to Instance';

  /// en: 'Copying…'
  String get copying => 'Copying…';

  /// en: 'Creative'
  String get creative => 'Creative';

  /// en: 'Easy'
  String get easy => 'Easy';

  /// en: 'Hard'
  String get hard => 'Hard';

  /// en: 'Loading worlds'
  String get loadingWorlds => 'Loading worlds';

  /// en: 'No matches'
  String get noMatchingWorldsOrBackups => 'No matches';

  /// en: 'No worlds or backups'
  String get noWorldsOrBackups => 'No worlds or backups';

  /// en: 'Normal'
  String get normal => 'Normal';

  /// en: 'Peaceful'
  String get peaceful => 'Peaceful';

  /// en: 'Create an independent world in ${source: String} without changing the backup or existing worlds.'
  String restoreCopyNotice({required String source}) =>
      'Create an independent world in ${source} without changing the backup or existing worlds.';

  /// en: 'Restore…'
  String get restoreFromBackup => 'Restore…';

  /// en: 'Restored as ${folder: String}'
  String restoredAs({required String folder}) => 'Restored as ${folder}';

  /// en: 'Search worlds and backups'
  String get searchWorldsAndBackups => 'Search worlds and backups';

  /// en: 'Worlds or instances changed. Choose again.'
  String get selectionChanged => 'Worlds or instances changed. Choose again.';

  /// en: 'From ${source: String}'
  String sourceInstance({required String source}) => 'From ${source}';

  /// en: 'Spectator'
  String get spectator => 'Spectator';

  /// en: 'Survival'
  String get survival => 'Survival';
}
