import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:provider/provider.dart';
import 'package:snotice_new/services/agent_hooks_service.dart';
import 'package:snotice_new/ui/screens/agent_hooks_page.dart';

class _FakeAgentHooksService extends AgentHooksService {
  _FakeAgentHooksService()
    : super(
        rootDirectory: '/tmp/demo',
        homeDirectory: '/tmp/demo',
        launcherDirectory: '/tmp/demo/bin',
      );

  @override
  Future<List<AgentHookStatus>> fetchStatuses() async {
    return const [
      AgentHookStatus(
        target: AgentHookTarget.claude,
        status: 'installed',
        detail: 'Claude Code hooks are installed.',
        path: '/tmp/demo/.claude/settings.json',
      ),
      AgentHookStatus(
        target: AgentHookTarget.codex,
        status: 'partial',
        detail: 'Codex hooks are partially installed.',
        path: '/tmp/demo/.codex/config.toml',
      ),
      AgentHookStatus(
        target: AgentHookTarget.opencode,
        status: 'absent',
        detail: 'OpenCode hooks are not installed.',
        path: '/tmp/demo/.config/opencode/plugins/snotice-notify.js',
      ),
    ];
  }

  @override
  Future<List<AgentHookDiagnostic>> inspectEnvironment() async {
    return const [
      AgentHookDiagnostic(
        title: 'SNotice CLI',
        detail: 'Unified CLI script is available.',
        level: AgentHookDiagnosticLevel.ok,
        path: '/tmp/demo/scripts/snotice.py',
      ),
      AgentHookDiagnostic(
        title: 'snotice launcher',
        detail: 'Launcher command is not installed yet.',
        level: AgentHookDiagnosticLevel.warning,
        path: '/tmp/demo/bin/snotice',
      ),
    ];
  }

  @override
  String buildSuggestedCommandForAction(
    String action, {
    AgentHookTarget? agent,
  }) {
    return 'python3 "/tmp/demo/scripts/snotice.py" $action';
  }
}

Widget _buildTestApp() {
  return Provider<AgentHooksService>.value(
    value: _FakeAgentHooksService(),
    child: const MaterialApp(home: Scaffold(body: AgentHooksPage())),
  );
}

void main() {
  testWidgets('renders page summary and hook actions', (tester) async {
    await tester.pumpWidget(_buildTestApp());
    await tester.pumpAndSettle();

    expect(find.text('Agent Hooks'), findsNWidgets(2));
    expect(find.text('Healthy agents'), findsOneWidget);
    expect(find.text('Needs attention'), findsOneWidget);
    expect(find.text('1/3'), findsOneWidget);
    expect(find.text('2'), findsWidgets);
    expect(find.text('Install all'), findsOneWidget);
    expect(find.text('Uninstall all'), findsOneWidget);
    expect(find.text('Refresh status'), findsWidgets);
    expect(find.text('Claude Code'), findsOneWidget);
    expect(find.text('Codex'), findsOneWidget);
    expect(find.text('OpenCode'), findsOneWidget);
    expect(find.text('Environment checks'), findsOneWidget);
  });
}
