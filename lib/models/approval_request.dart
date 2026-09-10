import 'approval_decision.dart';

class ApprovalRequest {
  static const List<ApprovalOption> defaultOptions = [
    ApprovalOption.allow,
    ApprovalOption.deny,
    ApprovalOption.later,
  ];

  final String requestId;
  final String agent;
  final String toolName;
  final String command;
  final String cwd;
  final String title;
  final String message;
  final List<ApprovalOption> options;
  final Map<String, dynamic>? rawPayload;
  final DateTime createdAt;
  final bool _hasInvalidOptions;

  ApprovalRequest({
    required this.requestId,
    required this.agent,
    required this.toolName,
    required this.command,
    required this.cwd,
    required this.title,
    required this.message,
    List<ApprovalOption>? options,
    this.rawPayload,
    DateTime? createdAt,
    bool hasInvalidOptions = false,
  }) : options = List<ApprovalOption>.unmodifiable(options ?? defaultOptions),
       createdAt = createdAt ?? DateTime.now(),
       _hasInvalidOptions = hasInvalidOptions;

  factory ApprovalRequest.fromJson(Map<String, dynamic> json) {
    final optionsResult = _parseOptions(json['options']);

    return ApprovalRequest(
      requestId: _parseString(json['requestId']) ?? '',
      agent: _parseString(json['agent']) ?? '',
      toolName: _parseString(json['toolName']) ?? '',
      command: _parseString(json['command']) ?? '',
      cwd: _parseString(json['cwd']) ?? '',
      title: _parseString(json['title']) ?? '',
      message: _parseString(json['message']) ?? '',
      options: optionsResult.options,
      rawPayload: _parseMap(json['rawPayload']),
      createdAt: _parseDateTime(json['createdAt']) ?? DateTime.now(),
      hasInvalidOptions: optionsResult.hasInvalidOptions,
    );
  }

  ApprovalRequest copyWith({
    String? requestId,
    String? agent,
    String? toolName,
    String? command,
    String? cwd,
    String? title,
    String? message,
    List<ApprovalOption>? options,
    Map<String, dynamic>? rawPayload,
    DateTime? createdAt,
  }) {
    return ApprovalRequest(
      requestId: requestId ?? this.requestId,
      agent: agent ?? this.agent,
      toolName: toolName ?? this.toolName,
      command: command ?? this.command,
      cwd: cwd ?? this.cwd,
      title: title ?? this.title,
      message: message ?? this.message,
      options: options ?? this.options,
      rawPayload: rawPayload ?? this.rawPayload,
      createdAt: createdAt ?? this.createdAt,
    );
  }

  Map<String, dynamic> toJson() {
    return {
      'requestId': requestId,
      'agent': agent,
      'toolName': toolName,
      'command': command,
      'cwd': cwd,
      'title': title,
      'message': message,
      'options': options.map((option) => option.value).toList(),
      if (rawPayload != null) 'rawPayload': rawPayload,
      'createdAt': createdAt.toIso8601String(),
    };
  }

  List<String> validate() {
    final errors = <String>[];
    if (requestId.trim().isEmpty) {
      errors.add('Field "requestId" is required.');
    }
    if (agent.trim().isEmpty) {
      errors.add('Field "agent" is required.');
    }
    if (toolName.trim().isEmpty) {
      errors.add('Field "toolName" is required.');
    }
    if (command.trim().isEmpty) {
      errors.add('Field "command" is required.');
    }
    if (cwd.trim().isEmpty) {
      errors.add('Field "cwd" is required.');
    }
    if (title.trim().isEmpty) {
      errors.add('Field "title" is required.');
    }
    if (message.trim().isEmpty) {
      errors.add('Field "message" is required.');
    }
    if (_hasInvalidOptions) {
      errors.add('Field "options" must contain only: allow, deny, later.');
    }
    if (options.isEmpty) {
      errors.add('Field "options" must not be empty.');
    }
    return errors;
  }

  static _ParsedOptions _parseOptions(dynamic value) {
    if (value is! List) {
      return const _ParsedOptions(
        options: ApprovalRequest.defaultOptions,
        hasInvalidOptions: false,
      );
    }

    final options = <ApprovalOption>[];
    var hasInvalidOptions = false;
    for (final item in value) {
      final option = ApprovalOption.tryParse(_parseString(item));
      if (option == null) {
        hasInvalidOptions = true;
        continue;
      }
      if (!options.contains(option)) {
        options.add(option);
      }
    }

    return _ParsedOptions(
      options: options.isEmpty ? ApprovalRequest.defaultOptions : options,
      hasInvalidOptions: hasInvalidOptions,
    );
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

  static Map<String, dynamic>? _parseMap(dynamic value) {
    if (value is Map<String, dynamic>) {
      return value;
    }
    if (value is Map) {
      return value.map((key, val) => MapEntry(key.toString(), val));
    }
    return null;
  }
}

class _ParsedOptions {
  const _ParsedOptions({
    required this.options,
    required this.hasInvalidOptions,
  });

  final List<ApprovalOption> options;
  final bool hasInvalidOptions;
}
