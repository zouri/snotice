enum ApprovalOption {
  allow,
  deny,
  later;

  String get value => name;

  static ApprovalOption? tryParse(String? rawValue) {
    switch (rawValue?.trim().toLowerCase()) {
      case 'allow':
        return ApprovalOption.allow;
      case 'deny':
        return ApprovalOption.deny;
      case 'later':
        return ApprovalOption.later;
      default:
        return null;
    }
  }
}

class ApprovalDecision {
  final String requestId;
  final ApprovalOption decision;
  final DateTime decidedAt;
  final bool _hasInvalidDecision;

  ApprovalDecision({
    required this.requestId,
    required this.decision,
    DateTime? decidedAt,
    bool hasInvalidDecision = false,
  }) : decidedAt = decidedAt ?? DateTime.now(),
       _hasInvalidDecision = hasInvalidDecision;

  factory ApprovalDecision.fromJson(Map<String, dynamic> json) {
    final rawDecision = _parseString(json['decision']);
    final decision = ApprovalOption.tryParse(rawDecision);

    return ApprovalDecision(
      requestId: _parseString(json['requestId']) ?? '',
      decision: decision ?? ApprovalOption.later,
      decidedAt: _parseDateTime(json['decidedAt']) ?? DateTime.now(),
      hasInvalidDecision: rawDecision != null && decision == null,
    );
  }

  Map<String, dynamic> toJson() {
    return {
      'requestId': requestId,
      'decision': decision.value,
      'decidedAt': decidedAt.toIso8601String(),
    };
  }

  List<String> validate() {
    final errors = <String>[];
    if (requestId.trim().isEmpty) {
      errors.add('Field "requestId" is required.');
    }
    if (_hasInvalidDecision) {
      errors.add('Field "decision" must be one of: allow, deny, later.');
    }
    return errors;
  }

  static String? _parseString(dynamic value) {
    if (value == null) {
      return null;
    }
    if (value is String) {
      return value;
    }
    return value.toString();
  }

  static DateTime? _parseDateTime(dynamic value) {
    final rawValue = _parseString(value);
    if (rawValue == null || rawValue.trim().isEmpty) {
      return null;
    }
    return DateTime.tryParse(rawValue.trim());
  }
}
