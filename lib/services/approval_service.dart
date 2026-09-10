import 'dart:async';

import 'package:flutter/foundation.dart';

import '../models/approval_decision.dart';
import '../models/approval_request.dart';
import 'flash_overlay_service.dart';
import 'logger_service.dart';

class ApprovalService extends ChangeNotifier {
  ApprovalService(this._logger, this._flashOverlayService, {int port = 8642})
    : _port = port;

  final LoggerService _logger;
  final FlashOverlayService _flashOverlayService;
  final Map<String, _PendingApproval> _pendingApprovals =
      <String, _PendingApproval>{};

  int _port;

  int get pendingCount => _pendingApprovals.length;

  List<ApprovalRequest> get pendingApprovals {
    final approvals = _pendingApprovals.values
        .map((entry) => entry.request)
        .toList();
    approvals.sort((a, b) => b.createdAt.compareTo(a.createdAt));
    return List<ApprovalRequest>.unmodifiable(approvals);
  }

  void updatePort(int port) {
    _port = port;
  }

  Future<ApprovalDecision> requestApproval(ApprovalRequest request) async {
    final existing = _pendingApprovals[request.requestId];
    if (existing != null) {
      return existing.completer.future;
    }

    final pending = _PendingApproval(request);
    _pendingApprovals[request.requestId] = pending;
    _logger.request(
      'Approval requested: ${request.title}',
      data: request.toJson(),
    );
    notifyListeners();

    unawaited(_presentApprovalDialog(request));
    return pending.completer.future;
  }

  Future<bool> respond(ApprovalDecision decision) async {
    final pending = _pendingApprovals[decision.requestId];
    if (pending == null) {
      _logger.warning(
        'Approval response ignored for unknown request: ${decision.requestId}',
      );
      return false;
    }

    if (decision.decision == ApprovalOption.later) {
      _logger.info(
        'Approval deferred: ${pending.request.title}',
        data: decision.toJson(),
      );
      notifyListeners();
      return true;
    }

    if (!pending.completer.isCompleted) {
      pending.completer.complete(decision);
    }
    _pendingApprovals.remove(decision.requestId);
    _logger.info(
      'Approval resolved: ${pending.request.title}',
      data: decision.toJson(),
    );
    notifyListeners();
    return true;
  }

  Future<bool> reopenApproval(String requestId) async {
    final pending = _pendingApprovals[requestId];
    if (pending == null) {
      return false;
    }

    _logger.info(
      'Reopening approval dialog: ${pending.request.title}',
      data: pending.request.toJson(),
    );
    await _presentApprovalDialog(pending.request);
    return true;
  }

  Future<void> _presentApprovalDialog(ApprovalRequest request) async {
    try {
      await _flashOverlayService.showApprovalDialog(
        request: request,
        responseUrl: _responseUrl,
      );
    } catch (e) {
      _logger.error(
        'Failed to show approval dialog for ${request.requestId}: $e',
        data: request.toJson(),
      );
    }
  }

  String get _responseUrl => 'http://127.0.0.1:$_port/api/approval/respond';
}

class _PendingApproval {
  _PendingApproval(this.request);

  final ApprovalRequest request;
  final Completer<ApprovalDecision> completer = Completer<ApprovalDecision>();
}
