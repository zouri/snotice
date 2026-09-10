import 'package:flutter/foundation.dart';

enum AppShellTab { callLogs, httpApi, notificationTest, agentHooks, settings }

class AppShellController extends ChangeNotifier {
  AppShellTab _currentTab = AppShellTab.callLogs;

  AppShellTab get currentTab => _currentTab;

  void select(AppShellTab tab) {
    if (_currentTab == tab) {
      return;
    }
    _currentTab = tab;
    notifyListeners();
  }
}
