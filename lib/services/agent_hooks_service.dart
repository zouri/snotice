import 'dart:io';

enum AgentHookTarget { claude, codex, opencode }

extension AgentHookTargetX on AgentHookTarget {
  String get cliValue => name;

  String get defaultConfigRelativePath {
    switch (this) {
      case AgentHookTarget.claude:
        return '.claude/settings.json';
      case AgentHookTarget.codex:
        return '.codex/config.toml';
      case AgentHookTarget.opencode:
        return '.config/opencode/plugins/snotice-notify.js';
    }
  }
}

enum AgentHookDiagnosticLevel { ok, warning, error }

class AgentHookDiagnostic {
  const AgentHookDiagnostic({
    required this.title,
    required this.detail,
    required this.level,
    this.path = '',
  });

  final String title;
  final String detail;
  final AgentHookDiagnosticLevel level;
  final String path;
}

class AgentHookStatus {
  const AgentHookStatus({
    required this.target,
    required this.status,
    required this.detail,
    required this.path,
  });

  final AgentHookTarget target;
  final String status;
  final String detail;
  final String path;

  bool get isInstalled => status == 'installed';
  bool get isHealthy => status == 'installed' || status == 'unchanged';
}

class AgentHooksCommandResult {
  const AgentHooksCommandResult({
    required this.action,
    required this.command,
    required this.exitCode,
    required this.stdout,
    required this.stderr,
    required this.usedPython,
  });

  final String action;
  final String command;
  final int exitCode;
  final String stdout;
  final String stderr;
  final String usedPython;

  bool get isSuccess => exitCode == 0;

  String get combinedOutput {
    final stdoutText = stdout.trim();
    final stderrText = stderr.trim();
    if (stdoutText.isEmpty) {
      return stderrText;
    }
    if (stderrText.isEmpty) {
      return stdoutText;
    }
    return '$stdoutText\n$stderrText';
  }
}

class AgentHooksService {
  AgentHooksService({
    String? rootDirectory,
    String? homeDirectory,
    String? launcherDirectory,
  }) : _rootDirectory = rootDirectory,
       _homeDirectory = homeDirectory,
       _launcherDirectory = launcherDirectory;

  final String? _rootDirectory;
  final String? _homeDirectory;
  final String? _launcherDirectory;

  String get rootDirectory => _rootDirectory ?? Directory.current.path;
  String get homeDirectory =>
      _homeDirectory ??
      Platform.environment['HOME'] ??
      Platform.environment['USERPROFILE'] ??
      rootDirectory;
  String get launcherDirectory {
    if (_launcherDirectory != null) {
      return _launcherDirectory;
    }
    if (Platform.isWindows) {
      return '$homeDirectory${Platform.pathSeparator}bin';
    }
    return '$homeDirectory${Platform.pathSeparator}.local${Platform.pathSeparator}bin';
  }

  String get cliScriptPath =>
      '$rootDirectory${Platform.pathSeparator}scripts${Platform.pathSeparator}snotice.py';
  String get launcherPath =>
      '$launcherDirectory${Platform.pathSeparator}snotice';

  String buildSuggestedCommand(String action) {
    return buildSuggestedCommandForAction(action);
  }

  String buildSuggestedCommandForAction(
    String action, {
    AgentHookTarget? agent,
  }) {
    final agentSuffix = agent == null ? '' : ' --agent ${agent.cliValue}';
    return 'python3 "$cliScriptPath" $action$agentSuffix';
  }

  Future<AgentHooksCommandResult> installHooks({AgentHookTarget? agent}) async {
    return _runCliAction('install-hooks', agent: agent);
  }

  Future<AgentHooksCommandResult> uninstallHooks({
    AgentHookTarget? agent,
  }) async {
    return _runCliAction('uninstall-hooks', agent: agent);
  }

  Future<AgentHooksCommandResult> hooksStatus({AgentHookTarget? agent}) async {
    return _runCliAction('hooks-status', agent: agent);
  }

  Future<List<AgentHookStatus>> fetchStatuses() async {
    final results = await Future.wait(
      AgentHookTarget.values.map(
        (target) async => parseStatus(target, await hooksStatus(agent: target)),
      ),
    );
    return results;
  }

  Future<List<AgentHookDiagnostic>> inspectEnvironment() async {
    final diagnostics = <AgentHookDiagnostic>[
      _cliScriptDiagnostic(),
      await _pythonDiagnostic(),
      _launcherDiagnostic(),
    ];

    diagnostics.addAll(AgentHookTarget.values.map(_configDiagnostic));
    return diagnostics;
  }

  AgentHookStatus parseStatus(
    AgentHookTarget target,
    AgentHooksCommandResult result,
  ) {
    final sections = _parseSections(result.combinedOutput);
    final section = sections[target.cliValue];
    if (section == null) {
      return AgentHookStatus(
        target: target,
        status: 'error',
        detail: result.combinedOutput.trim().isEmpty
            ? 'No status output returned.'
            : result.combinedOutput.trim(),
        path: '',
      );
    }

    return AgentHookStatus(
      target: target,
      status: section.status,
      detail: section.detail,
      path: section.path,
    );
  }

  AgentHookDiagnostic _cliScriptDiagnostic() {
    final file = File(cliScriptPath);
    return AgentHookDiagnostic(
      title: 'SNotice CLI',
      detail: file.existsSync()
          ? 'Unified CLI script is available.'
          : 'Unified CLI script is missing.',
      level: file.existsSync()
          ? AgentHookDiagnosticLevel.ok
          : AgentHookDiagnosticLevel.error,
      path: cliScriptPath,
    );
  }

  Future<AgentHookDiagnostic> _pythonDiagnostic() async {
    final executable = await _resolvePythonExecutable();
    return AgentHookDiagnostic(
      title: 'Python runtime',
      detail: executable == null
          ? 'No python3/python executable was found in PATH.'
          : 'Using $executable to run SNotice hook commands.',
      level: executable == null
          ? AgentHookDiagnosticLevel.error
          : AgentHookDiagnosticLevel.ok,
      path: executable ?? '',
    );
  }

  AgentHookDiagnostic _launcherDiagnostic() {
    final file = File(launcherPath);
    final exists = file.existsSync();
    final executable = exists && _isExecutable(file.statSync().mode);
    return AgentHookDiagnostic(
      title: 'snotice launcher',
      detail: !exists
          ? 'Launcher command is not installed yet.'
          : executable
          ? 'Launcher command is installed and executable.'
          : 'Launcher command exists but is not executable.',
      level: !exists
          ? AgentHookDiagnosticLevel.warning
          : executable
          ? AgentHookDiagnosticLevel.ok
          : AgentHookDiagnosticLevel.error,
      path: launcherPath,
    );
  }

  AgentHookDiagnostic _configDiagnostic(AgentHookTarget target) {
    final path =
        '$homeDirectory${Platform.pathSeparator}${target.defaultConfigRelativePath.replaceAll('/', Platform.pathSeparator)}';
    final file = File(path);
    return AgentHookDiagnostic(
      title: '${target.cliValue} config',
      detail: file.existsSync()
          ? 'Agent config file exists.'
          : 'Agent config file does not exist yet.',
      level: file.existsSync()
          ? AgentHookDiagnosticLevel.ok
          : AgentHookDiagnosticLevel.warning,
      path: path,
    );
  }

  Future<AgentHooksCommandResult> _runCliAction(
    String action, {
    AgentHookTarget? agent,
  }) async {
    final scriptFile = File(cliScriptPath);
    if (!scriptFile.existsSync()) {
      return AgentHooksCommandResult(
        action: action,
        command: buildSuggestedCommandForAction(action, agent: agent),
        exitCode: 1,
        stdout: '',
        stderr: 'SNotice CLI not found at $cliScriptPath',
        usedPython: '',
      );
    }

    final command = buildSuggestedCommandForAction(action, agent: agent);
    final executable = await _resolvePythonExecutable();
    if (executable == null) {
      return AgentHooksCommandResult(
        action: action,
        command: command,
        exitCode: 1,
        stdout: '',
        stderr: 'Unable to find a Python runtime.',
        usedPython: '',
      );
    }

    try {
      final args = <String>[cliScriptPath, action];
      if (agent != null) {
        args.addAll(['--agent', agent.cliValue]);
      }

      final result = await Process.run(
        executable,
        args,
        workingDirectory: rootDirectory,
      );

      return AgentHooksCommandResult(
        action: action,
        command: command,
        exitCode: result.exitCode,
        stdout: result.stdout?.toString() ?? '',
        stderr: result.stderr?.toString() ?? '',
        usedPython: executable,
      );
    } on ProcessException catch (error) {
      return AgentHooksCommandResult(
        action: action,
        command: command,
        exitCode: 1,
        stdout: '',
        stderr: error.message,
        usedPython: executable,
      );
    }
  }

  Future<String?> _resolvePythonExecutable() async {
    for (final candidate in const <String>['python3', 'python']) {
      try {
        final result = await Process.run(candidate, ['--version']);
        if (result.exitCode == 0) {
          return candidate;
        }
      } on ProcessException {
        // Try the next candidate.
      }
    }
    return null;
  }

  bool _isExecutable(int mode) {
    if (Platform.isWindows) {
      return true;
    }
    return (mode & 0x49) != 0;
  }

  Map<String, _StatusSection> _parseSections(String output) {
    final sections = <String, _StatusSection>{};
    String? currentName;
    String? currentStatus;
    var currentPath = '';
    var currentDetail = '';

    void commit() {
      if (currentName == null || currentStatus == null) {
        return;
      }
      final name = currentName;
      final status = currentStatus;
      sections[name] = _StatusSection(
        status: status,
        path: currentPath,
        detail: currentDetail,
      );
    }

    for (final rawLine in output.split('\n')) {
      final line = rawLine.trimRight();
      final match = RegExp(r'^\[([^\]]+)\]\s+(\S+)$').firstMatch(line);
      if (match != null) {
        commit();
        currentName = match.group(1);
        currentStatus = match.group(2);
        currentPath = '';
        currentDetail = '';
        continue;
      }

      if (currentName == null) {
        continue;
      }

      final trimmed = line.trimLeft();
      if (trimmed.startsWith('path: ')) {
        currentPath = trimmed.substring('path: '.length).trim();
      } else if (trimmed.startsWith('detail: ')) {
        currentDetail = trimmed.substring('detail: '.length).trim();
      }
    }

    commit();
    return sections;
  }
}

class _StatusSection {
  const _StatusSection({
    required this.status,
    required this.path,
    required this.detail,
  });

  final String status;
  final String path;
  final String detail;
}
