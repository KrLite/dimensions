import 'dart:ui' show Locale, PlatformDispatcher;

import 'package:flutter/foundation.dart' show SynchronousFuture;
import 'package:flutter/widgets.dart' show LocalizationsDelegate;
import 'package:prism_ui/prism_ui.dart';

import 'i18n/strings.g.dart';

export 'i18n/strings.g.dart';

bool _simplifiedChinese(Locale locale) =>
    locale.languageCode == 'zh' &&
    (locale.scriptCode == 'Hans' ||
        (locale.scriptCode == null &&
            !const {'TW', 'HK', 'MO'}.contains(locale.countryCode)));

// Traditional Chinese is not yet translated. Don't let a language-only
// match silently substitute Simplified Chinese for a Hant system locale.
AppLocale resolveLanguage(String setting, Locale system) {
  if (setting != 'system') return AppLocaleUtils.parse(setting);
  if (system.languageCode == 'zh' && !_simplifiedChinese(system)) {
    return AppLocale.en;
  }
  return AppLocaleUtils.parse(system.toLanguageTag());
}

void applyLanguage(String setting) {
  final next = resolveLanguage(setting, PlatformDispatcher.instance.locale);
  if (next != LocaleSettings.currentLocale) LocaleSettings.setLocaleSync(next);
}

class PrismStrings extends LocalizationsDelegate<UiLocalizations> {
  const PrismStrings();
  @override
  bool isSupported(Locale locale) =>
      locale.languageCode == 'en' || _simplifiedChinese(locale);
  @override
  Future<UiLocalizations> load(Locale locale) => SynchronousFuture(
    _Strings(AppLocaleUtils.parse(locale.toLanguageTag()).translations),
  );
  @override
  bool shouldReload(PrismStrings old) => false;
}

class _Strings implements UiLocalizations {
  const _Strings(this.t);
  final Translations t;
  @override
  String get back => t.common.back;
  @override
  String get cancel => t.common.cancel;
  @override
  String get clearSearch => t.common.clearSearch;
  @override
  String get close => t.common.close;
  @override
  String get copy => t.common.copy;
  @override
  String get cut => t.common.cut;
  @override
  String get dialog => t.common.dialog;
  @override
  String get hidePassword => t.common.hidePassword;
  @override
  String get more => t.common.more;
  @override
  String get noSearchResults => t.common.noSearchResults;
  @override
  String get paste => t.common.paste;
  @override
  String get reset => t.common.reset;
  @override
  String get select => t.common.select;
  @override
  String get search => t.common.search;
  @override
  String get selectAll => t.common.selectAll;
  @override
  String get showLess => t.common.showLess;
  @override
  String get showMore => t.common.showMore;
  @override
  String get showPassword => t.common.showPassword;
  @override
  String get sort => t.common.sort;
  @override
  String get submit => t.common.submit;
}
