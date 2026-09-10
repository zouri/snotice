import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:snotice_new/services/agent_hooks_service.dart';

void main() {
  group('AgentHooksService', () {
    test('buildSuggestedCommand points to unified snotice cli', () {
      final service = AgentHooksService(rootDirectory: '/tmp/demo');

      expect(
        service.buildSuggestedCommand('install-hooks'),
        'python3 "/tmp/demo/scripts/snotice.py" install-hooks',
      );
    });

    test('returns a clean error when cli script is missing', () async {
      final tempDir = await Directory.systemTemp.createTemp('snotice-hooks');
      addTearDown(() => tempDir.delete(recursive: true));

      final service = AgentHooksService(rootDirectory: tempDir.path);
      final result = await service.hooksStatus();

      expect(result.isSuccess, isFalse);
      expect(result.stderr, contains('SNotice CLI not found'));
    });

    test('parses per-agent status blocks from cli output', () {
      final service = AgentHooksService(rootDirectory: '/tmp/demo');
      const result = AgentHooksCommandResult(
        action: 'hooks-status',
        command:
            'python3 "/tmp/demo/scripts/snotice.py" hooks-status --agent claude',
        exitCode: 0,
        stdout: '''
[command] installed
  path: /Users/demo/.local/bin/snotice
  detail: Launcher command is installed.
[claude] installed
  path: /Users/demo/.claude/settings.json
  detail: Claude Code hooks are installed.
''',
        stderr: '',
        usedPython: 'python3',
      );

      final status = service.parseStatus(AgentHookTarget.claude, result);

      expect(status.target, AgentHookTarget.claude);
      expect(status.status, 'installed');
      expect(status.detail, 'Claude Code hooks are installed.');
      expect(status.path, '/Users/demo/.claude/settings.json');
    });

    test(
      'inspectEnvironment reports missing launcher and config files',
      () async {
        final tempDir = await Directory.systemTemp.createTemp('snotice-diag');
        addTearDown(() => tempDir.delete(recursive: true));

        final service = AgentHooksService(
          rootDirectory: tempDir.path,
          homeDirectory: tempDir.path,
          launcherDirectory: '${tempDir.path}/bin',
        );

        final diagnostics = await service.inspectEnvironment();

        expect(diagnostics.any((item) => item.title == 'SNotice CLI'), isTrue);
        expect(
          diagnostics.any(
            (item) =>
                item.title == 'snotice launcher' &&
                item.level == AgentHookDiagnosticLevel.warning,
          ),
          isTrue,
        );
        expect(
          diagnostics.any(
            (item) =>
                item.title == 'claude config' &&
                item.level == AgentHookDiagnosticLevel.warning,
          ),
          isTrue,
        );
      },
    );
  });
}
