import 'dart:ui' show Locale, PlatformDispatcher;

import 'package:flutter/foundation.dart' show SynchronousFuture;
import 'package:flutter/widgets.dart' show LocalizationsDelegate;
import 'package:prism_ui/prism_ui.dart';

bool _simplifiedChinese(Locale locale) =>
    locale.languageCode == 'zh' &&
    (locale.scriptCode == 'Hans' ||
        (locale.scriptCode == null &&
            !const {'TW', 'HK', 'MO'}.contains(locale.countryCode)));

Locale? languageOverride;

String tr(String en, String zh) =>
    _simplifiedChinese(languageOverride ?? PlatformDispatcher.instance.locale)
    ? zh
    : en;

class PrismStrings extends LocalizationsDelegate<UiLocalizations> {
  const PrismStrings();
  @override
  bool isSupported(Locale locale) =>
      locale.languageCode == 'en' || _simplifiedChinese(locale);
  @override
  Future<UiLocalizations> load(Locale locale) => SynchronousFuture(_Strings());
  @override
  bool shouldReload(PrismStrings old) => false;
}

class _Strings implements UiLocalizations {
  @override
  String get back => tr('Back', '返回');
  @override
  String get cancel => tr('Cancel', '取消');
  @override
  String get clearSearch => tr('Clear search', '清除搜索内容');
  @override
  String get close => tr('Close', '关闭');
  @override
  String get copy => tr('Copy', '复制');
  @override
  String get cut => tr('Cut', '剪切');
  @override
  String get dialog => tr('Dialog', '对话框');
  @override
  String get hidePassword => tr('Hide password', '隐藏密码');
  @override
  String get more => tr('More', '更多');
  @override
  String get noSearchResults => tr('No search results', '没有搜索结果');
  @override
  String get paste => tr('Paste', '粘贴');
  @override
  String get reset => tr('Reset', '重置');
  @override
  String get select => tr('Select', '选择');
  @override
  String get search => tr('Search', '搜索');
  @override
  String get selectAll => tr('Select all', '全选');
  @override
  String get showLess => tr('Show less', '收起');
  @override
  String get showMore => tr('Show more', '显示更多');
  @override
  String get showPassword => tr('Show password', '显示密码');
  @override
  String get sort => tr('Sort', '排序');
  @override
  String get submit => tr('Submit', '提交');
}
