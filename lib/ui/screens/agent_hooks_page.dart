import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:provider/provider.dart';

import '../../services/agent_hooks_service.dart';
import '../../theme/app_colors.dart';
import '../../theme/app_text_styles.dart';
import '../widgets/common/page_header.dart';
import '../widgets/main/shell_dimensions.dart';

class AgentHooksPage extends StatefulWidget {
  const AgentHooksPage({super.key});

  @override
  State<AgentHooksPage> createState() => _AgentHooksPageState();
}

class _AgentHooksPageState extends State<AgentHooksPage> {
  List<AgentHookStatus> _statuses = const [];
  List<AgentHookDiagnostic> _diagnostics = const [];
  AgentHooksCommandResult? _result;
  bool _isBusy = false;

  bool get _isZh => Localizations.localeOf(context).languageCode == 'zh';

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      unawaited(_refreshStatuses());
    });
  }

  Future<void> _runAction(String action, {AgentHookTarget? agent}) async {
    if (_isBusy) {
      return;
    }

    final service = context.read<AgentHooksService>();
    setState(() {
      _isBusy = true;
    });

    late final AgentHooksCommandResult result;
    switch (action) {
      case 'install-hooks':
        result = await service.installHooks(agent: agent);
        break;
      case 'uninstall-hooks':
        result = await service.uninstallHooks(agent: agent);
        break;
      case 'hooks-status':
        result = await service.hooksStatus(agent: agent);
        break;
      default:
        result = AgentHooksCommandResult(
          action: action,
          command: service.buildSuggestedCommand(action),
          exitCode: 1,
          stdout: '',
          stderr: 'Unsupported action: $action',
          usedPython: '',
        );
        break;
    }

    if (!mounted) {
      return;
    }

    setState(() {
      _isBusy = false;
      _result = result;
    });

    await _refreshStatuses();
    if (!mounted) {
      return;
    }

    final message = result.isSuccess
        ? (_isZh ? 'Agent hooks 操作已完成。' : 'Agent hooks action completed.')
        : (_isZh ? 'Agent hooks 操作失败。' : 'Agent hooks action failed.');
    ScaffoldMessenger.of(
      context,
    ).showSnackBar(SnackBar(content: Text(message)));
  }

  Future<void> _copyInstallCommand() async {
    final service = context.read<AgentHooksService>();
    final command = service.buildSuggestedCommandForAction('install-hooks');
    await Clipboard.setData(ClipboardData(text: command));
    if (!mounted) {
      return;
    }

    ScaffoldMessenger.of(context).showSnackBar(
      SnackBar(
        content: Text(
          _isZh ? '已复制 hooks 安装命令。' : 'Copied hooks install command.',
        ),
      ),
    );
  }

  Future<void> _refreshStatuses() async {
    final service = context.read<AgentHooksService>();
    final statuses = await service.fetchStatuses();
    final diagnostics = await service.inspectEnvironment();
    if (!mounted) {
      return;
    }

    setState(() {
      _statuses = statuses;
      _diagnostics = diagnostics;
    });
  }

  @override
  Widget build(BuildContext context) {
    final brightness = Theme.of(context).brightness;
    final service = context.read<AgentHooksService>();
    final healthyAgents = _statuses.where((status) => status.isHealthy).length;
    final attentionAgents = _statuses
        .where((status) => !status.isHealthy)
        .length;
    final installedAgents = _statuses
        .where((status) => status.isInstalled)
        .length;
    final environmentWarnings = _diagnostics
        .where((diagnostic) => diagnostic.level != AgentHookDiagnosticLevel.ok)
        .length;
    final subtitle = _isZh
        ? '安装、卸载并检查 Claude / Codex / OpenCode 的本地 hooks 集成。'
        : 'Install, remove, and inspect local hook integrations for Claude, Codex, and OpenCode.';

    return ColoredBox(
      color: AppColors.workspaceBackgroundFor(brightness),
      child: Column(
        children: [
          PageHeader(
            title: 'Agent Hooks',
            subtitle: subtitle,
            trailing: SizedBox(
              height: ShellDimensions.buttonHeight,
              child: FilledButton.tonalIcon(
                onPressed: _isBusy ? null : () => unawaited(_refreshStatuses()),
                icon: const Icon(Icons.health_and_safety_rounded, size: 18),
                label: Text(_isZh ? '刷新状态' : 'Refresh status'),
              ),
            ),
          ),
          Expanded(
            child: ListView(
              padding: const EdgeInsets.fromLTRB(
                ShellDimensions.pagePadding,
                0,
                ShellDimensions.pagePadding,
                ShellDimensions.pagePadding,
              ),
              children: [
                _HooksSummaryGrid(
                  isZh: _isZh,
                  healthyAgents: healthyAgents,
                  attentionAgents: attentionAgents,
                  installedAgents: installedAgents,
                  environmentWarnings: environmentWarnings,
                ),
                const SizedBox(height: ShellDimensions.sectionGap),
                AgentHooksCard(
                  isZh: _isZh,
                  isBusy: _isBusy,
                  statuses: _statuses,
                  diagnostics: _diagnostics,
                  result: _result,
                  installCommand: service.buildSuggestedCommandForAction(
                    'install-hooks',
                  ),
                  onInstall: (agent) =>
                      _runAction('install-hooks', agent: agent),
                  onUninstall: (agent) =>
                      _runAction('uninstall-hooks', agent: agent),
                  onStatus: (agent) => _runAction('hooks-status', agent: agent),
                  onCopyCommand: _copyInstallCommand,
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

class _HooksSummaryGrid extends StatelessWidget {
  const _HooksSummaryGrid({
    required this.isZh,
    required this.healthyAgents,
    required this.attentionAgents,
    required this.installedAgents,
    required this.environmentWarnings,
  });

  final bool isZh;
  final int healthyAgents;
  final int attentionAgents;
  final int installedAgents;
  final int environmentWarnings;

  @override
  Widget build(BuildContext context) {
    final brightness = Theme.of(context).brightness;
    final colorScheme = Theme.of(context).colorScheme;

    return Wrap(
      spacing: 12,
      runSpacing: 12,
      children: [
        _SummaryStatCard(
          title: isZh ? '状态健康' : 'Healthy agents',
          value: '$healthyAgents/3',
          description: isZh ? '已可正常工作' : 'Ready to use',
          tone: AppColors.successFor(brightness),
          icon: Icons.check_circle_rounded,
        ),
        _SummaryStatCard(
          title: isZh ? '需要处理' : 'Needs attention',
          value: '$attentionAgents',
          description: isZh ? '存在缺失或冲突' : 'Missing or conflicted',
          tone: attentionAgents == 0
              ? colorScheme.outline
              : const Color(0xFFF59E0B),
          icon: Icons.warning_amber_rounded,
        ),
        _SummaryStatCard(
          title: isZh ? '已安装' : 'Installed',
          value: '$installedAgents',
          description: isZh ? '当前已启用的 agent' : 'Agents currently enabled',
          tone: colorScheme.primary,
          icon: Icons.extension_rounded,
        ),
        _SummaryStatCard(
          title: isZh ? '环境提示' : 'Environment warnings',
          value: '$environmentWarnings',
          description: isZh ? '运行环境检查项' : 'CLI / config checks',
          tone: environmentWarnings == 0
              ? AppColors.successFor(brightness)
              : colorScheme.error,
          icon: Icons.health_and_safety_rounded,
        ),
      ],
    );
  }
}

class _SummaryStatCard extends StatelessWidget {
  const _SummaryStatCard({
    required this.title,
    required this.value,
    required this.description,
    required this.tone,
    required this.icon,
  });

  final String title;
  final String value;
  final String description;
  final Color tone;
  final IconData icon;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;

    return ConstrainedBox(
      constraints: const BoxConstraints(minWidth: 180, maxWidth: 240),
      child: Card(
        child: Padding(
          padding: const EdgeInsets.all(ShellDimensions.cardPadding),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Container(
                width: 38,
                height: 38,
                decoration: BoxDecoration(
                  color: tone.withValues(alpha: 0.12),
                  borderRadius: BorderRadius.circular(12),
                ),
                child: Icon(icon, color: tone, size: 20),
              ),
              const SizedBox(height: 14),
              Text(
                title,
                style: AppTextStyles.labelMd.copyWith(
                  color: colorScheme.onSurfaceVariant,
                ),
              ),
              const SizedBox(height: 6),
              Text(
                value,
                style: AppTextStyles.headlineLg.copyWith(
                  color: colorScheme.onSurface,
                  fontSize: 28,
                ),
              ),
              const SizedBox(height: 4),
              Text(
                description,
                style: AppTextStyles.bodySm.copyWith(
                  color: colorScheme.onSurfaceVariant,
                  height: 1.4,
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class AgentHooksCard extends StatelessWidget {
  const AgentHooksCard({
    required this.isZh,
    required this.isBusy,
    required this.statuses,
    required this.diagnostics,
    required this.result,
    required this.installCommand,
    required this.onInstall,
    required this.onUninstall,
    required this.onStatus,
    required this.onCopyCommand,
    super.key,
  });

  final bool isZh;
  final bool isBusy;
  final List<AgentHookStatus> statuses;
  final List<AgentHookDiagnostic> diagnostics;
  final AgentHooksCommandResult? result;
  final String installCommand;
  final Future<void> Function(AgentHookTarget? agent) onInstall;
  final Future<void> Function(AgentHookTarget? agent) onUninstall;
  final Future<void> Function(AgentHookTarget? agent) onStatus;
  final Future<void> Function() onCopyCommand;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final hasResult = result != null;
    final isSuccess = result?.isSuccess ?? false;
    final output = result?.combinedOutput ?? '';

    return Card(
      child: Padding(
        padding: const EdgeInsets.all(ShellDimensions.cardPadding),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(
              'Agent Hooks',
              style: AppTextStyles.cardTitle.copyWith(
                color: colorScheme.onSurface,
              ),
            ),
            const SizedBox(height: 6),
            Text(
              isZh
                  ? '为 Claude / Codex / OpenCode 安装或移除 SNotice 的本地 hooks 集成。'
                  : 'Install or remove local SNotice hook integrations for Claude, Codex, and OpenCode.',
              style: AppTextStyles.bodySm.copyWith(
                color: colorScheme.onSurfaceVariant,
                height: 1.45,
              ),
            ),
            const SizedBox(height: 14),
            Wrap(
              spacing: 10,
              runSpacing: 10,
              children: [
                FilledButton.icon(
                  onPressed: isBusy ? null : () => unawaited(onInstall(null)),
                  icon: const Icon(Icons.download_rounded, size: 18),
                  label: Text(isZh ? '安装全部' : 'Install all'),
                ),
                OutlinedButton.icon(
                  onPressed: isBusy ? null : () => unawaited(onUninstall(null)),
                  icon: const Icon(Icons.delete_outline_rounded, size: 18),
                  label: Text(isZh ? '卸载全部' : 'Uninstall all'),
                ),
                OutlinedButton.icon(
                  onPressed: isBusy ? null : () => unawaited(onStatus(null)),
                  icon: const Icon(Icons.health_and_safety_rounded, size: 18),
                  label: Text(isZh ? '刷新状态' : 'Refresh status'),
                ),
                TextButton.icon(
                  onPressed: isBusy ? null : () => unawaited(onCopyCommand()),
                  icon: const Icon(Icons.content_copy_rounded, size: 18),
                  label: Text(isZh ? '复制命令' : 'Copy command'),
                ),
              ],
            ),
            const SizedBox(height: 14),
            _CommandPreview(
              title: isZh ? '默认安装命令' : 'Default install command',
              command: installCommand,
            ),
            if (diagnostics.isNotEmpty) ...[
              const SizedBox(height: 14),
              _AgentHookDiagnosticsBlock(isZh: isZh, diagnostics: diagnostics),
            ],
            if (statuses.isNotEmpty) ...[
              const SizedBox(height: 14),
              for (final status in statuses) ...[
                _AgentHookStatusTile(
                  isZh: isZh,
                  status: status,
                  isBusy: isBusy,
                  onInstall: () => onInstall(status.target),
                  onUninstall: () => onUninstall(status.target),
                  onRefresh: () => onStatus(status.target),
                ),
                if (status != statuses.last) const SizedBox(height: 10),
              ],
            ],
            if (isBusy) ...[
              const SizedBox(height: 14),
              Row(
                children: [
                  const SizedBox(
                    width: 18,
                    height: 18,
                    child: CircularProgressIndicator(strokeWidth: 2.2),
                  ),
                  const SizedBox(width: 10),
                  Expanded(
                    child: Text(
                      isZh
                          ? '正在执行 hooks 命令，请稍候...'
                          : 'Running hooks command, please wait...',
                      style: AppTextStyles.bodySm.copyWith(
                        color: colorScheme.onSurfaceVariant,
                      ),
                    ),
                  ),
                ],
              ),
            ] else if (hasResult) ...[
              const SizedBox(height: 14),
              Container(
                width: double.infinity,
                padding: const EdgeInsets.all(14),
                decoration: BoxDecoration(
                  color:
                      (isSuccess
                              ? AppColors.successFor(
                                  Theme.of(context).brightness,
                                )
                              : colorScheme.error)
                          .withValues(alpha: 0.08),
                  borderRadius: BorderRadius.circular(16),
                  border: Border.all(
                    color:
                        (isSuccess
                                ? AppColors.successFor(
                                    Theme.of(context).brightness,
                                  )
                                : colorScheme.error)
                            .withValues(alpha: 0.18),
                  ),
                ),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      isSuccess
                          ? (isZh ? '最近一次执行成功' : 'Last action succeeded')
                          : (isZh ? '最近一次执行失败' : 'Last action failed'),
                      style: AppTextStyles.labelMd.copyWith(
                        color: isSuccess
                            ? AppColors.successFor(Theme.of(context).brightness)
                            : colorScheme.error,
                      ),
                    ),
                    const SizedBox(height: 8),
                    Text(
                      result!.command,
                      style: AppTextStyles.codeSm.copyWith(
                        color: colorScheme.onSurface,
                      ),
                    ),
                    if (output.trim().isNotEmpty) ...[
                      const SizedBox(height: 10),
                      Text(
                        output,
                        style: AppTextStyles.bodySm.copyWith(
                          color: colorScheme.onSurfaceVariant,
                          height: 1.45,
                        ),
                      ),
                    ],
                  ],
                ),
              ),
            ],
          ],
        ),
      ),
    );
  }
}

class _AgentHookDiagnosticsBlock extends StatelessWidget {
  const _AgentHookDiagnosticsBlock({
    required this.isZh,
    required this.diagnostics,
  });

  final bool isZh;
  final List<AgentHookDiagnostic> diagnostics;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;

    return Container(
      width: double.infinity,
      padding: const EdgeInsets.all(12),
      decoration: BoxDecoration(
        color: colorScheme.surfaceContainerHighest.withValues(alpha: 0.34),
        borderRadius: BorderRadius.circular(14),
        border: Border.all(color: colorScheme.outlineVariant),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            isZh ? '环境检查' : 'Environment checks',
            style: AppTextStyles.labelMd.copyWith(
              color: colorScheme.onSurfaceVariant,
            ),
          ),
          const SizedBox(height: 10),
          for (final diagnostic in diagnostics) ...[
            _AgentHookDiagnosticTile(isZh: isZh, diagnostic: diagnostic),
            if (diagnostic != diagnostics.last) const SizedBox(height: 8),
          ],
        ],
      ),
    );
  }
}

class _AgentHookDiagnosticTile extends StatelessWidget {
  const _AgentHookDiagnosticTile({
    required this.isZh,
    required this.diagnostic,
  });

  final bool isZh;
  final AgentHookDiagnostic diagnostic;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final brightness = Theme.of(context).brightness;
    final tone = switch (diagnostic.level) {
      AgentHookDiagnosticLevel.ok => AppColors.successFor(brightness),
      AgentHookDiagnosticLevel.warning => const Color(0xFFF59E0B),
      AgentHookDiagnosticLevel.error => colorScheme.error,
    };
    final icon = switch (diagnostic.level) {
      AgentHookDiagnosticLevel.ok => Icons.check_circle_rounded,
      AgentHookDiagnosticLevel.warning => Icons.warning_amber_rounded,
      AgentHookDiagnosticLevel.error => Icons.error_rounded,
    };
    final label = switch (diagnostic.level) {
      AgentHookDiagnosticLevel.ok => isZh ? '正常' : 'OK',
      AgentHookDiagnosticLevel.warning => isZh ? '注意' : 'Warning',
      AgentHookDiagnosticLevel.error => isZh ? '错误' : 'Error',
    };

    return Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Icon(icon, color: tone, size: 18),
        const SizedBox(width: 10),
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Row(
                children: [
                  Expanded(
                    child: Text(
                      diagnostic.title,
                      style: AppTextStyles.bodyMd.copyWith(
                        color: colorScheme.onSurface,
                        fontWeight: FontWeight.w600,
                      ),
                    ),
                  ),
                  Text(
                    label,
                    style: AppTextStyles.labelMd.copyWith(color: tone),
                  ),
                ],
              ),
              const SizedBox(height: 2),
              Text(
                diagnostic.detail,
                style: AppTextStyles.bodySm.copyWith(
                  color: colorScheme.onSurfaceVariant,
                  height: 1.4,
                ),
              ),
              if (diagnostic.path.trim().isNotEmpty) ...[
                const SizedBox(height: 4),
                Text(
                  diagnostic.path,
                  style: AppTextStyles.codeSm.copyWith(
                    color: colorScheme.onSurface,
                  ),
                ),
              ],
            ],
          ),
        ),
      ],
    );
  }
}

class _AgentHookStatusTile extends StatelessWidget {
  const _AgentHookStatusTile({
    required this.isZh,
    required this.status,
    required this.isBusy,
    required this.onInstall,
    required this.onUninstall,
    required this.onRefresh,
  });

  final bool isZh;
  final AgentHookStatus status;
  final bool isBusy;
  final Future<void> Function() onInstall;
  final Future<void> Function() onUninstall;
  final Future<void> Function() onRefresh;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final brightness = Theme.of(context).brightness;
    final title = switch (status.target) {
      AgentHookTarget.claude => 'Claude Code',
      AgentHookTarget.codex => 'Codex',
      AgentHookTarget.opencode => 'OpenCode',
    };
    final statusLabel = switch (status.status) {
      'installed' => isZh ? '已安装' : 'Installed',
      'unchanged' => isZh ? '已安装' : 'Installed',
      'partial' => isZh ? '部分安装' : 'Partial',
      'conflict' => isZh ? '有冲突' : 'Conflict',
      'absent' => isZh ? '未安装' : 'Not installed',
      _ => isZh ? '错误' : 'Error',
    };
    final tone = switch (status.status) {
      'installed' || 'unchanged' => AppColors.successFor(brightness),
      'absent' => colorScheme.outline,
      _ => colorScheme.error,
    };

    return Container(
      padding: const EdgeInsets.all(12),
      decoration: BoxDecoration(
        color: colorScheme.surface.withValues(alpha: 0.76),
        borderRadius: BorderRadius.circular(14),
        border: Border.all(color: colorScheme.outlineVariant),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            children: [
              Expanded(
                child: Text(
                  title,
                  style: AppTextStyles.bodyMd.copyWith(
                    color: colorScheme.onSurface,
                    fontWeight: FontWeight.w600,
                  ),
                ),
              ),
              Text(
                statusLabel,
                style: AppTextStyles.labelMd.copyWith(color: tone),
              ),
            ],
          ),
          const SizedBox(height: 6),
          Text(
            status.detail.trim().isEmpty
                ? (isZh ? '暂无详细信息。' : 'No details available.')
                : status.detail,
            style: AppTextStyles.bodySm.copyWith(
              color: colorScheme.onSurfaceVariant,
              height: 1.45,
            ),
          ),
          if (status.path.trim().isNotEmpty) ...[
            const SizedBox(height: 6),
            Text(
              status.path,
              style: AppTextStyles.codeSm.copyWith(
                color: colorScheme.onSurface,
              ),
            ),
          ],
          const SizedBox(height: 10),
          Wrap(
            spacing: 10,
            runSpacing: 10,
            children: [
              FilledButton.tonal(
                onPressed: isBusy ? null : () => unawaited(onRefresh()),
                child: Text(isZh ? '刷新' : 'Refresh'),
              ),
              if (!status.isInstalled)
                FilledButton(
                  onPressed: isBusy ? null : () => unawaited(onInstall()),
                  child: Text(isZh ? '安装' : 'Install'),
                )
              else
                OutlinedButton(
                  onPressed: isBusy ? null : () => unawaited(onUninstall()),
                  child: Text(isZh ? '卸载' : 'Uninstall'),
                ),
            ],
          ),
        ],
      ),
    );
  }
}

class _CommandPreview extends StatelessWidget {
  const _CommandPreview({required this.title, required this.command});

  final String title;
  final String command;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;

    return DecoratedBox(
      decoration: BoxDecoration(
        color: colorScheme.surfaceContainerHighest.withValues(alpha: 0.48),
        borderRadius: BorderRadius.circular(14),
        border: Border.all(color: colorScheme.outlineVariant),
      ),
      child: Padding(
        padding: const EdgeInsets.all(12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(
              title,
              style: AppTextStyles.labelMd.copyWith(
                color: colorScheme.onSurfaceVariant,
              ),
            ),
            const SizedBox(height: 6),
            SelectableText(
              command,
              style: AppTextStyles.codeSm.copyWith(
                color: colorScheme.onSurface,
              ),
            ),
          ],
        ),
      ),
    );
  }
}
