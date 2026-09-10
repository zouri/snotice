import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:snotice_new/models/approval_decision.dart';
import 'package:snotice_new/models/approval_request.dart';
import 'package:snotice_new/services/approval_service.dart';
import 'package:snotice_new/services/flash_overlay_service.dart';
import 'package:snotice_new/services/logger_service.dart';

class _FakeFlashOverlayService extends FlashOverlayService {
  _FakeFlashOverlayService(super.logger);

  int approvalDialogCount = 0;
  ApprovalRequest? lastApprovalRequest;
  String? lastResponseUrl;

  @override
  Future<void> showApprovalDialog({
    required ApprovalRequest request,
    required String responseUrl,
  }) async {
    approvalDialogCount++;
    lastApprovalRequest = request;
    lastResponseUrl = responseUrl;
  }
}

ApprovalRequest _request({String requestId = 'req-1'}) {
  return ApprovalRequest(
    requestId: requestId,
    agent: 'claude',
    toolName: 'Bash',
    command: 'flutter test',
    cwd: '/tmp/demo',
    title: '[Claude] 命令审批请求',
    message: 'Claude 需要你的确认后才能继续执行这条 Bash 命令。',
  );
}

void main() {
  group('ApprovalService', () {
    late LoggerService logger;
    late _FakeFlashOverlayService flashOverlayService;
    late ApprovalService approvalService;

    setUp(() {
      logger = LoggerService();
      flashOverlayService = _FakeFlashOverlayService(logger);
      approvalService = ApprovalService(
        logger,
        flashOverlayService,
        port: 8642,
      );
    });

    test('creates a pending approval and opens dialog', () async {
      unawaited(approvalService.requestApproval(_request()));
      await Future<void>.delayed(Duration.zero);

      expect(approvalService.pendingCount, 1);
      expect(flashOverlayService.approvalDialogCount, 1);
      expect(flashOverlayService.lastApprovalRequest?.requestId, 'req-1');
      expect(
        flashOverlayService.lastResponseUrl,
        'http://127.0.0.1:8642/api/approval/respond',
      );
    });

    test('later keeps request pending until final decision', () async {
      final decisionFuture = approvalService.requestApproval(_request());
      await Future<void>.delayed(Duration.zero);

      final laterAccepted = await approvalService.respond(
        ApprovalDecision(requestId: 'req-1', decision: ApprovalOption.later),
      );

      expect(laterAccepted, isTrue);
      expect(approvalService.pendingCount, 1);

      final allowAccepted = await approvalService.respond(
        ApprovalDecision(requestId: 'req-1', decision: ApprovalOption.allow),
      );

      expect(allowAccepted, isTrue);
      final decision = await decisionFuture;
      expect(decision.decision, ApprovalOption.allow);
      expect(approvalService.pendingCount, 0);
    });

    test('reopen shows dialog again for existing pending request', () async {
      unawaited(approvalService.requestApproval(_request()));
      await Future<void>.delayed(Duration.zero);

      final reopened = await approvalService.reopenApproval('req-1');

      expect(reopened, isTrue);
      expect(flashOverlayService.approvalDialogCount, 2);
    });
  });
}
