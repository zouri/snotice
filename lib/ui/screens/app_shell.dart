import 'dart:io';

import 'package:flutter/material.dart';
import 'package:provider/provider.dart';
import 'package:window_manager/window_manager.dart';

import '../../l10n/app_localizations.dart';
import '../../providers/app_shell_controller.dart';
import '../../providers/server_provider.dart';
import '../../theme/app_animation.dart';
import '../../theme/app_text_styles.dart';
import '../widgets/main/shell_dimensions.dart';
import 'agent_hooks_page.dart';
import 'call_log_page.dart';
import 'home_screen.dart';
import 'http_api_page.dart';
import 'notification_test_page.dart';

class AppShell extends StatefulWidget {
  const AppShell({super.key});

  @override
  State<AppShell> createState() => _AppShellState();
}

class _AppShellState extends State<AppShell> {
  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final brightness = Theme.of(context).brightness;
    final l10n = AppLocalizations.of(context)!;
    final shellController = context.watch<AppShellController>();
    final currentTab = shellController.currentTab;
    final chromeBackground = brightness == Brightness.dark
        ? const Color(0xFF0F182A)
        : const Color(0xFFDCE3ED);
    final topBandHeight = Platform.isMacOS
        ? 0.0
        : ShellDimensions.shellFrameHeight;

    return Scaffold(
      backgroundColor: chromeBackground,
      body: SafeArea(
        top: false,
        child: Row(
          children: [
            _SideNav(
              selectedTab: currentTab,
              topInset: Platform.isMacOS ? 40 : 10,
              onSelect: shellController.select,
              callLogsLabel: l10n.navCallLogs,
              httpApiLabel: l10n.navHttpApi,
              notificationTestLabel: l10n.navNotificationTest,
              agentHooksLabel: 'Agent Hooks',
              settingsLabel: l10n.navSettings,
              serverRunningLabel: l10n.trayServiceRunning,
              serverStoppedLabel: l10n.trayServiceNotRunning,
            ),
            Expanded(
              child: Stack(
                children: [
                  Positioned.fill(
                    child: ColoredBox(
                      color: colorScheme.surface,
                      child: IndexedStack(
                        index: currentTab.index,
                        children: const [
                          CallLogPage(),
                          HttpApiPage(),
                          NotificationTestPage(),
                          AgentHooksPage(),
                          HomeScreen(),
                        ],
                      ),
                    ),
                  ),
                  if (topBandHeight > 0)
                    Positioned(
                      top: 0,
                      left: 0,
                      right: 0,
                      height: topBandHeight,
                      child: Row(
                        children: [
                          const Expanded(
                            child: DragToMoveArea(child: SizedBox.expand()),
                          ),
                          _WindowControls(brightness: brightness),
                        ],
                      ),
                    ),
                  if (Platform.isMacOS)
                    const Positioned(
                      top: 0,
                      left: 0,
                      right: 0,
                      height: 28,
                      child: DragToMoveArea(child: SizedBox.expand()),
                    ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _SideNav extends StatelessWidget {
  const _SideNav({
    required this.selectedTab,
    required this.topInset,
    required this.onSelect,
    required this.callLogsLabel,
    required this.httpApiLabel,
    required this.notificationTestLabel,
    required this.agentHooksLabel,
    required this.settingsLabel,
    required this.serverRunningLabel,
    required this.serverStoppedLabel,
  });

  final AppShellTab selectedTab;
  final double topInset;
  final ValueChanged<AppShellTab> onSelect;
  final String callLogsLabel;
  final String httpApiLabel;
  final String notificationTestLabel;
  final String agentHooksLabel;
  final String settingsLabel;
  final String serverRunningLabel;
  final String serverStoppedLabel;

  @override
  Widget build(BuildContext context) {
    final brightness = Theme.of(context).brightness;
    final sidebarBackground = brightness == Brightness.dark
        ? const Color(0xFF101A2D)
        : const Color(0xFF5D6882);
    final dividerColor = Colors.white.withValues(alpha: 0.10);
    final statusTextColor = Colors.white.withValues(alpha: 0.84);

    return Container(
      width: ShellDimensions.sidebarWidth + 18,
      decoration: BoxDecoration(
        color: sidebarBackground,
        border: Border(right: BorderSide(color: dividerColor)),
      ),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(16, 0, 16, 14),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            DragToMoveArea(child: SizedBox(height: topInset)),
            _SideNavItem(
              label: callLogsLabel,
              active: selectedTab == AppShellTab.callLogs,
              icon: Icons.bolt_rounded,
              onTap: () => onSelect(AppShellTab.callLogs),
            ),
            const SizedBox(height: 4),
            _SideNavItem(
              label: httpApiLabel,
              active: selectedTab == AppShellTab.httpApi,
              icon: Icons.menu_book_rounded,
              onTap: () => onSelect(AppShellTab.httpApi),
            ),
            const SizedBox(height: 4),
            _SideNavItem(
              label: notificationTestLabel,
              active: selectedTab == AppShellTab.notificationTest,
              icon: Icons.science_rounded,
              onTap: () => onSelect(AppShellTab.notificationTest),
            ),
            const SizedBox(height: 4),
            _SideNavItem(
              label: agentHooksLabel,
              active: selectedTab == AppShellTab.agentHooks,
              icon: Icons.extension_rounded,
              onTap: () => onSelect(AppShellTab.agentHooks),
            ),
            const SizedBox(height: 4),
            _SideNavItem(
              label: settingsLabel,
              active: selectedTab == AppShellTab.settings,
              icon: Icons.tune_rounded,
              onTap: () => onSelect(AppShellTab.settings),
            ),
            const Spacer(),
            Consumer<ServerProvider>(
              builder: (context, serverProvider, _) {
                final isRunning = serverProvider.isRunning;
                final indicatorColor = isRunning
                    ? const Color(0xFF39D98A)
                    : const Color(0xFFFF6B6B);

                return Container(
                  padding: const EdgeInsets.symmetric(
                    horizontal: 12,
                    vertical: 12,
                  ),
                  decoration: BoxDecoration(
                    color: Colors.white.withValues(alpha: 0.08),
                    borderRadius: BorderRadius.circular(14),
                    border: Border.all(
                      color: Colors.white.withValues(alpha: 0.1),
                    ),
                  ),
                  child: Row(
                    children: [
                      Container(
                        width: 8,
                        height: 8,
                        decoration: BoxDecoration(
                          color: indicatorColor,
                          shape: BoxShape.circle,
                        ),
                      ),
                      const SizedBox(width: 8),
                      Expanded(
                        child: Text(
                          isRunning ? serverRunningLabel : serverStoppedLabel,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: AppTextStyles.labelMd.copyWith(
                            color: statusTextColor,
                          ),
                        ),
                      ),
                    ],
                  ),
                );
              },
            ),
          ],
        ),
      ),
    );
  }
}

class _WindowControls extends StatefulWidget {
  const _WindowControls({required this.brightness});

  final Brightness brightness;

  @override
  State<_WindowControls> createState() => _WindowControlsState();
}

class _WindowControlsState extends State<_WindowControls> with WindowListener {
  bool _isMaximized = false;

  @override
  void initState() {
    super.initState();
    windowManager.addListener(this);
    _syncMaximizeState();
  }

  @override
  void dispose() {
    windowManager.removeListener(this);
    super.dispose();
  }

  Future<void> _syncMaximizeState() async {
    final isMaximized = await windowManager.isMaximized();
    if (!mounted) {
      return;
    }
    setState(() {
      _isMaximized = isMaximized;
    });
  }

  @override
  void onWindowMaximize() {
    if (!mounted) {
      return;
    }
    setState(() {
      _isMaximized = true;
    });
  }

  @override
  void onWindowUnmaximize() {
    if (!mounted) {
      return;
    }
    setState(() {
      _isMaximized = false;
    });
  }

  @override
  Widget build(BuildContext context) {
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        WindowCaptionButton.minimize(
          brightness: widget.brightness,
          onPressed: () => windowManager.minimize(),
        ),
        if (_isMaximized)
          WindowCaptionButton.unmaximize(
            brightness: widget.brightness,
            onPressed: () => windowManager.unmaximize(),
          )
        else
          WindowCaptionButton.maximize(
            brightness: widget.brightness,
            onPressed: () => windowManager.maximize(),
          ),
        WindowCaptionButton.close(
          brightness: widget.brightness,
          onPressed: () => windowManager.close(),
        ),
      ],
    );
  }
}

class _SideNavItem extends StatelessWidget {
  const _SideNavItem({
    required this.label,
    required this.active,
    required this.icon,
    required this.onTap,
  });

  final String label;
  final bool active;
  final IconData icon;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final foregroundColor = active
        ? Colors.white
        : Colors.white.withValues(alpha: 0.82);

    return Material(
      color: Colors.transparent,
      child: InkWell(
        borderRadius: BorderRadius.circular(16),
        onTap: onTap,
        child: AnimatedContainer(
          duration: AppAnimation.fast,
          curve: AppAnimation.easeOut,
          height: 42,
          padding: const EdgeInsets.symmetric(horizontal: 12),
          decoration: BoxDecoration(
            borderRadius: BorderRadius.circular(16),
            color: active
                ? Colors.white.withValues(alpha: 0.16)
                : Colors.transparent,
            border: Border.all(
              color: active
                  ? Colors.white.withValues(alpha: 0.18)
                  : Colors.transparent,
            ),
          ),
          child: Row(
            children: [
              Icon(icon, color: foregroundColor, size: 16),
              const SizedBox(width: 10),
              Expanded(
                child: Text(
                  label,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: AppTextStyles.bodyMd.copyWith(
                    fontSize: ShellDimensions.navLabelSize,
                    color: foregroundColor,
                    fontWeight: FontWeight.w600,
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
