import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:snotice_new/models/approval_decision.dart';
import 'package:snotice_new/overlay_main.dart';

Widget _buildTestApp({required ValueChanged<ApprovalOption> onDecision}) {
  return MaterialApp(
    home: Scaffold(
      body: ApprovalDialogCard(
        title: '[Claude] 命令审批请求',
        message: 'Claude 需要你的确认后才能继续执行这条 Bash 命令。',
        command: 'flutter test',
        cwd: '/tmp/demo',
        options: ApprovalOption.values,
        isSubmitting: false,
        onDecision: onDecision,
      ),
    ),
  );
}

void main() {
  testWidgets('renders command, cwd, and all approval buttons', (tester) async {
    ApprovalOption? selected;

    await tester.pumpWidget(
      _buildTestApp(
        onDecision: (decision) {
          selected = decision;
        },
      ),
    );
    await tester.pumpAndSettle();

    expect(find.text('[Claude] 命令审批请求'), findsOneWidget);
    expect(find.text('flutter test'), findsOneWidget);
    expect(find.text('/tmp/demo'), findsOneWidget);
    expect(find.text('同意'), findsOneWidget);
    expect(find.text('拒绝'), findsOneWidget);
    expect(find.text('稍后'), findsOneWidget);

    await tester.tap(find.text('稍后'));
    await tester.pumpAndSettle();
    expect(selected, ApprovalOption.later);
  });
}
