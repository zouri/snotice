import 'dart:convert';
import 'dart:io';
import 'dart:math' as math;

import 'package:desktop_multi_window/desktop_multi_window.dart';
import 'package:flutter/material.dart';
import 'package:window_manager/window_manager.dart';

import 'models/approval_decision.dart';
import 'utils/color_value_utils.dart';

void overlayMain(List<String> args) async {
  WidgetsFlutterBinding.ensureInitialized();
  await windowManager.ensureInitialized();

  final controller = await WindowController.fromCurrentEngine();
  final arguments = _parseArguments(controller.arguments);
  final windowType =
      _parseString(arguments['windowType'])?.toLowerCase() ?? 'flash';

  if (windowType == 'approval') {
    await _configureOverlayWindow(windowType: windowType, effect: 'approval');
    runApp(
      ApprovalOverlayApp(
        requestId: _parseString(arguments['requestId']) ?? '',
        title: _parseString(arguments['title']) ?? 'Claude 命令审批',
        message: _parseString(arguments['message']) ?? 'Claude 正在等待你批准执行命令。',
        command: _parseString(arguments['command']) ?? '',
        cwd: _parseString(arguments['cwd']) ?? '',
        responseUrl: _parseString(arguments['responseUrl']) ?? '',
        options: _parseDecisionOptions(arguments['options']),
      ),
    );
    return;
  }

  final effect = _parseString(arguments['effect'])?.toLowerCase() ?? 'full';
  final color = _parseString(arguments['color']) ?? '#FF0000';
  final duration = _parseInt(arguments['duration']) ?? 500;

  await _configureOverlayWindow(windowType: windowType, effect: effect);

  if (effect == 'barrage') {
    final text = _parseString(arguments['text'])?.trim() ?? '';
    final speed = _parseDouble(arguments['speed']) ?? 120;
    final fontSize = _parseDouble(arguments['fontSize']) ?? 28;
    final lane = _parseString(arguments['lane']) ?? 'top';
    final repeat = _parseInt(arguments['repeat']) ?? 1;

    runApp(
      BarrageOverlayApp(
        text: text.isEmpty ? 'SNotice' : text,
        color: color,
        duration: duration,
        speed: speed,
        fontSize: fontSize,
        lane: lane,
        repeat: repeat,
      ),
    );
    return;
  }

  runApp(FlashOverlayApp(color: color, duration: duration));
}

Map<String, dynamic> _parseArguments(String rawArguments) {
  if (rawArguments.isEmpty) {
    return {};
  }

  try {
    final decoded = jsonDecode(rawArguments);
    if (decoded is Map<String, dynamic>) {
      return decoded;
    }
    if (decoded is Map) {
      return decoded.map((key, value) => MapEntry(key.toString(), value));
    }
  } catch (_) {
    // Ignore invalid arguments.
  }
  return {};
}

int? _parseInt(dynamic value) {
  if (value is int) {
    return value;
  }
  if (value is double) {
    return value.toInt();
  }
  if (value is String) {
    return int.tryParse(value.trim());
  }
  return null;
}

double? _parseDouble(dynamic value) {
  if (value is double) {
    return value;
  }
  if (value is int) {
    return value.toDouble();
  }
  if (value is String) {
    return double.tryParse(value.trim());
  }
  return null;
}

String? _parseString(dynamic value) {
  if (value == null) {
    return null;
  }
  if (value is String) {
    return value;
  }
  return value.toString();
}

List<ApprovalOption> _parseDecisionOptions(dynamic value) {
  if (value is! List) {
    return ApprovalOption.values;
  }

  final options = value
      .map((item) => ApprovalOption.tryParse(_parseString(item)))
      .whereType<ApprovalOption>()
      .toList();
  return options.isEmpty ? ApprovalOption.values : options;
}

Future<void> _configureOverlayWindow({
  required String windowType,
  required String effect,
}) async {
  if (windowType == 'approval') {
    const windowOptions = WindowOptions(
      size: Size(760, 520),
      minimumSize: Size(640, 420),
      backgroundColor: Colors.transparent,
      skipTaskbar: true,
      titleBarStyle: TitleBarStyle.hidden,
      alwaysOnTop: true,
    );

    await windowManager.waitUntilReadyToShow(windowOptions, () async {
      await windowManager.setSkipTaskbar(true);
      await windowManager.setAlwaysOnTop(true);
      await windowManager.setFullScreen(false);
      await windowManager.setMinimumSize(const Size(640, 420));
      await windowManager.setSize(const Size(760, 520));
      await windowManager.center();
      await windowManager.setOpacity(1.0);
      await windowManager.setIgnoreMouseEvents(false);
      await windowManager.show();
      await windowManager.focus();
    });
    return;
  }

  const windowOptions = WindowOptions(
    backgroundColor: Colors.transparent,
    skipTaskbar: true,
    titleBarStyle: TitleBarStyle.hidden,
    alwaysOnTop: true,
  );

  await windowManager.waitUntilReadyToShow(windowOptions, () async {
    await windowManager.setSkipTaskbar(true);
    await windowManager.setAlwaysOnTop(true);
    await windowManager.setFullScreen(true);

    if (effect == 'barrage') {
      await windowManager.setOpacity(1.0);
      try {
        await windowManager.setIgnoreMouseEvents(true, forward: true);
      } catch (_) {
        await windowManager.setIgnoreMouseEvents(true);
      }
    } else {
      await windowManager.setOpacity(0.5);
      await windowManager.setIgnoreMouseEvents(false);
    }

    await windowManager.show();
  });
}

Future<void> submitApprovalDecision({
  required String responseUrl,
  required String requestId,
  required ApprovalOption decision,
}) async {
  final client = HttpClient();
  try {
    final uri = Uri.parse(responseUrl);
    final request = await client.postUrl(uri);
    request.headers.contentType = ContentType.json;
    request.write(
      jsonEncode({'requestId': requestId, 'decision': decision.value}),
    );

    final response = await request.close();
    final body = await utf8.decoder.bind(response).join();
    if (response.statusCode < 200 || response.statusCode >= 300) {
      throw HttpException(
        'Approval response failed: ${response.statusCode} $body',
        uri: uri,
      );
    }
  } finally {
    client.close(force: true);
  }
}

class FlashOverlayApp extends StatelessWidget {
  const FlashOverlayApp({
    super.key,
    required this.color,
    required this.duration,
  });

  final String color;
  final int duration;

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      debugShowCheckedModeBanner: false,
      home: FlashOverlayScreen(color: color, duration: duration),
    );
  }
}

class ApprovalOverlayApp extends StatelessWidget {
  const ApprovalOverlayApp({
    super.key,
    required this.requestId,
    required this.title,
    required this.message,
    required this.command,
    required this.cwd,
    required this.responseUrl,
    required this.options,
  });

  final String requestId;
  final String title;
  final String message;
  final String command;
  final String cwd;
  final String responseUrl;
  final List<ApprovalOption> options;

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      debugShowCheckedModeBanner: false,
      theme: ThemeData(
        colorScheme: ColorScheme.fromSeed(seedColor: const Color(0xFF3458E6)),
        useMaterial3: true,
      ),
      home: ApprovalOverlayScreen(
        requestId: requestId,
        title: title,
        message: message,
        command: command,
        cwd: cwd,
        responseUrl: responseUrl,
        options: options,
      ),
    );
  }
}

class ApprovalOverlayScreen extends StatefulWidget {
  const ApprovalOverlayScreen({
    super.key,
    required this.requestId,
    required this.title,
    required this.message,
    required this.command,
    required this.cwd,
    required this.responseUrl,
    required this.options,
  });

  final String requestId;
  final String title;
  final String message;
  final String command;
  final String cwd;
  final String responseUrl;
  final List<ApprovalOption> options;

  @override
  State<ApprovalOverlayScreen> createState() => _ApprovalOverlayScreenState();
}

class _ApprovalOverlayScreenState extends State<ApprovalOverlayScreen> {
  bool _submitting = false;
  String? _errorMessage;

  Future<void> _handleDecision(ApprovalOption decision) async {
    if (_submitting) {
      return;
    }

    setState(() {
      _submitting = true;
      _errorMessage = null;
    });

    try {
      await submitApprovalDecision(
        responseUrl: widget.responseUrl,
        requestId: widget.requestId,
        decision: decision,
      );
      await _closeOverlayWindow();
    } catch (e) {
      if (!mounted) {
        return;
      }
      setState(() {
        _submitting = false;
        _errorMessage = '提交审批结果失败：$e';
      });
    }
  }

  Future<void> _closeOverlayWindow() async {
    try {
      await windowManager.close();
    } catch (_) {
      if (mounted) {
        Navigator.of(context).pop();
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;

    return Scaffold(
      backgroundColor: const Color(0x12000000),
      body: Center(
        child: Padding(
          padding: const EdgeInsets.all(24),
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 760),
            child: ApprovalDialogCard(
              title: widget.title,
              message: widget.message,
              command: widget.command,
              cwd: widget.cwd,
              options: widget.options,
              isSubmitting: _submitting,
              errorMessage: _errorMessage,
              onDecision: _handleDecision,
              backgroundColor: colorScheme.surface,
            ),
          ),
        ),
      ),
    );
  }
}

class ApprovalDialogCard extends StatelessWidget {
  const ApprovalDialogCard({
    super.key,
    required this.title,
    required this.message,
    required this.command,
    required this.cwd,
    required this.options,
    required this.isSubmitting,
    required this.onDecision,
    this.errorMessage,
    this.backgroundColor,
  });

  final String title;
  final String message;
  final String command;
  final String cwd;
  final List<ApprovalOption> options;
  final bool isSubmitting;
  final String? errorMessage;
  final ValueChanged<ApprovalOption> onDecision;
  final Color? backgroundColor;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;

    return Card(
      elevation: 18,
      color: backgroundColor,
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(24)),
      child: Padding(
        padding: const EdgeInsets.all(24),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Container(
                  width: 44,
                  height: 44,
                  decoration: BoxDecoration(
                    color: const Color(0xFFF59E0B).withValues(alpha: 0.16),
                    borderRadius: BorderRadius.circular(14),
                  ),
                  child: const Icon(
                    Icons.gpp_maybe_rounded,
                    color: Color(0xFFF59E0B),
                  ),
                ),
                const SizedBox(width: 14),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        title,
                        style: Theme.of(context).textTheme.headlineSmall,
                      ),
                      const SizedBox(height: 6),
                      Text(
                        message,
                        style: Theme.of(context).textTheme.bodyMedium?.copyWith(
                          color: colorScheme.onSurfaceVariant,
                          height: 1.45,
                        ),
                      ),
                    ],
                  ),
                ),
              ],
            ),
            const SizedBox(height: 18),
            _ApprovalDetailBlock(label: '命令', value: command, monospace: true),
            const SizedBox(height: 12),
            _ApprovalDetailBlock(label: '工作目录', value: cwd, monospace: true),
            if (errorMessage != null && errorMessage!.trim().isNotEmpty) ...[
              const SizedBox(height: 14),
              Text(
                errorMessage!,
                style: Theme.of(
                  context,
                ).textTheme.bodySmall?.copyWith(color: colorScheme.error),
              ),
            ],
            const SizedBox(height: 20),
            Wrap(
              spacing: 12,
              runSpacing: 12,
              children: options.map((option) {
                final label = switch (option) {
                  ApprovalOption.allow => '同意',
                  ApprovalOption.deny => '拒绝',
                  ApprovalOption.later => '稍后',
                };

                if (option == ApprovalOption.allow) {
                  return FilledButton.icon(
                    onPressed: isSubmitting ? null : () => onDecision(option),
                    icon: const Icon(Icons.check_rounded),
                    label: Text(label),
                  );
                }

                if (option == ApprovalOption.deny) {
                  return FilledButton.tonalIcon(
                    onPressed: isSubmitting ? null : () => onDecision(option),
                    icon: const Icon(Icons.close_rounded),
                    label: Text(label),
                  );
                }

                return OutlinedButton.icon(
                  onPressed: isSubmitting ? null : () => onDecision(option),
                  icon: const Icon(Icons.schedule_rounded),
                  label: Text(label),
                );
              }).toList(),
            ),
          ],
        ),
      ),
    );
  }
}

class _ApprovalDetailBlock extends StatelessWidget {
  const _ApprovalDetailBlock({
    required this.label,
    required this.value,
    this.monospace = false,
  });

  final String label;
  final String value;
  final bool monospace;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;

    return DecoratedBox(
      decoration: BoxDecoration(
        color: colorScheme.surfaceContainerHighest.withValues(alpha: 0.52),
        borderRadius: BorderRadius.circular(18),
        border: Border.all(
          color: colorScheme.outlineVariant.withValues(alpha: 0.72),
        ),
      ),
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(
              label,
              style: Theme.of(context).textTheme.labelMedium?.copyWith(
                color: colorScheme.onSurfaceVariant,
              ),
            ),
            const SizedBox(height: 6),
            SelectableText(
              value,
              style: Theme.of(context).textTheme.bodyMedium?.copyWith(
                fontFamily: monospace ? 'Menlo' : null,
                height: 1.45,
                color: colorScheme.onSurface,
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class FlashOverlayScreen extends StatefulWidget {
  const FlashOverlayScreen({
    super.key,
    required this.color,
    required this.duration,
  });

  final String color;
  final int duration;

  @override
  State<FlashOverlayScreen> createState() => _FlashOverlayScreenState();
}

class _FlashOverlayScreenState extends State<FlashOverlayScreen>
    with SingleTickerProviderStateMixin {
  late AnimationController _controller;
  late Animation<double> _opacityAnimation;
  late Color _flashColor;

  @override
  void initState() {
    super.initState();
    _flashColor = parseColorValue(widget.color);

    _controller = AnimationController(
      vsync: this,
      duration: Duration(milliseconds: widget.duration),
    );

    _opacityAnimation = Tween<double>(
      begin: 0.0,
      end: 0.8,
    ).animate(CurvedAnimation(parent: _controller, curve: Curves.easeInOut));

    _startAnimation();
  }

  Future<void> _startAnimation() async {
    await _controller.forward();
    await Future.delayed(Duration(milliseconds: widget.duration));
    await _controller.reverse();
    await _closeOverlayWindow();
  }

  Future<void> _closeOverlayWindow() async {
    try {
      await windowManager.close();
    } catch (_) {
      if (mounted) {
        Navigator.of(context).pop();
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      backgroundColor: Colors.transparent,
      body: AnimatedBuilder(
        animation: _opacityAnimation,
        builder: (context, child) {
          return Container(
            color: _flashColor.withValues(alpha: _opacityAnimation.value),
            child: const SizedBox.expand(),
          );
        },
      ),
    );
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }
}

class BarrageOverlayApp extends StatelessWidget {
  const BarrageOverlayApp({
    super.key,
    required this.text,
    required this.color,
    required this.duration,
    required this.speed,
    required this.fontSize,
    required this.lane,
    required this.repeat,
  });

  final String text;
  final String color;
  final int duration;
  final double speed;
  final double fontSize;
  final String lane;
  final int repeat;

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      debugShowCheckedModeBanner: false,
      home: BarrageOverlayScreen(
        text: text,
        color: color,
        duration: duration,
        speed: speed,
        fontSize: fontSize,
        lane: lane,
        repeat: repeat,
      ),
    );
  }
}

class BarrageOverlayScreen extends StatefulWidget {
  const BarrageOverlayScreen({
    super.key,
    required this.text,
    required this.color,
    required this.duration,
    required this.speed,
    required this.fontSize,
    required this.lane,
    required this.repeat,
  });

  final String text;
  final String color;
  final int duration;
  final double speed;
  final double fontSize;
  final String lane;
  final int repeat;

  @override
  State<BarrageOverlayScreen> createState() => _BarrageOverlayScreenState();
}

class _BarrageOverlayScreenState extends State<BarrageOverlayScreen>
    with SingleTickerProviderStateMixin {
  static const int _maxBarrageRepeat = 8;

  late final AnimationController _controller;
  late final Color _textColor;
  late final TextStyle _textStyle;
  bool _started = false;
  double _textWidth = 0;
  double _startX = 0;
  double _endX = 0;
  int _repeatCount = 1;
  double _itemHeight = 48;
  double _rowSpacing = 60;
  double _devicePixelRatio = 1.0;
  final math.Random _random = math.Random();
  List<_BarrageItemLayout> _barrageItems = <_BarrageItemLayout>[];
  List<Widget> _barrageBubbles = <Widget>[];

  @override
  void initState() {
    super.initState();
    _textColor = parseColorValue(widget.color);
    _textStyle = TextStyle(
      color: _textColor,
      fontSize: math.max(12, widget.fontSize),
      fontWeight: FontWeight.w700,
      height: 1.2,
      shadows: const [
        Shadow(color: Color(0x80000000), blurRadius: 8, offset: Offset(0, 1)),
        Shadow(color: Color(0x4D000000), blurRadius: 3, offset: Offset(0, 0)),
      ],
    );
    _controller = AnimationController(vsync: this);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_started) {
      return;
    }
    _started = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) {
        return;
      }
      _startAnimation();
    });
  }

  Future<void> _startAnimation() async {
    final media = MediaQuery.of(context);
    final screenWidth = media.size.width;
    final screenHeight = media.size.height;
    _devicePixelRatio = media.devicePixelRatio;
    _textWidth = _measureTextWidth(widget.text, _textStyle);
    final textHeight = _measureTextHeight(widget.text, _textStyle);
    _itemHeight = textHeight;
    _rowSpacing = _resolveRowSpacing(_itemHeight);
    _repeatCount = widget.repeat <= 0
        ? 1
        : math.min(widget.repeat, _maxBarrageRepeat);
    _startX = screenWidth + 40;
    _endX = -_textWidth - 60;

    final laneY = screenHeight * _laneFactor();
    final rowTops = _buildRandomRowTops(laneY: laneY, maxHeight: screenHeight);
    _barrageItems = List<_BarrageItemLayout>.generate(_repeatCount, (index) {
      return _BarrageItemLayout(
        rowTop: rowTops[index],
        spawnOffsetX: _randomBetween(-screenWidth * 0.18, screenWidth * 0.35),
        endExtra: _randomBetween(0, screenWidth * 0.2),
        initialProgress: _randomBetween(0.06, 0.42),
        speedFactor: _randomBetween(0.82, 1.2),
      );
    });
    _barrageBubbles = List<Widget>.generate(
      _repeatCount,
      (index) => RepaintBoundary(
        key: ValueKey<String>('barrage-bubble-$index'),
        child: _BarrageBubble(text: widget.text, textStyle: _textStyle),
      ),
    );

    final farthestStartX = _startX + screenWidth * 0.35;
    final farthestEndX = _endX - screenWidth * 0.2;
    final distance = farthestStartX - farthestEndX;
    final speed = math.max(1.0, widget.speed) * 0.82;
    final travelMs = (distance / speed * 1000).round();
    final effectiveMs = math.max(widget.duration, travelMs);

    _controller.duration = Duration(milliseconds: effectiveMs);

    try {
      await _controller.forward(from: 0);
    } finally {
      await _closeOverlayWindow();
    }
  }

  double _measureTextWidth(String text, TextStyle style) {
    final painter = TextPainter(
      text: TextSpan(text: text, style: style),
      maxLines: 1,
      textDirection: TextDirection.ltr,
    )..layout();

    return painter.width;
  }

  double _measureTextHeight(String text, TextStyle style) {
    final painter = TextPainter(
      text: TextSpan(text: text, style: style),
      maxLines: 1,
      textDirection: TextDirection.ltr,
    )..layout();

    return painter.height;
  }

  double _laneFactor() {
    switch (widget.lane.toLowerCase()) {
      case 'middle':
        return 0.5;
      case 'bottom':
        return 0.82;
      case 'top':
      default:
        return 0.18;
    }
  }

  double _resolveRowSpacing(double itemHeight) {
    return math.max(36.0, math.min(120.0, itemHeight + 12.0));
  }

  List<double> _buildRandomRowTops({
    required double laneY,
    required double maxHeight,
  }) {
    final rows = List<double>.generate(_repeatCount, (index) {
      final lane = widget.lane.toLowerCase();
      final rawTop = switch (lane) {
        'bottom' => laneY - index * _rowSpacing,
        'middle' => laneY + _middleSignedStep(index) * _rowSpacing,
        _ => laneY + index * _rowSpacing,
      };
      final jitter = _randomBetween(-_rowSpacing * 0.35, _rowSpacing * 0.35);
      return _clampTop(rawTop + jitter, maxHeight);
    });
    rows.shuffle(_random);
    return rows;
  }

  double _middleSignedStep(int index) {
    if (index == 0) {
      return 0;
    }
    final level = ((index + 1) / 2).floorToDouble();
    return index.isOdd ? level : -level;
  }

  double _clampTop(double top, double maxHeight) {
    final maxTop = math.max(0.0, maxHeight - _itemHeight);
    return top.clamp(0.0, maxTop);
  }

  double _randomBetween(double min, double max) {
    return min + _random.nextDouble() * (max - min);
  }

  Future<void> _closeOverlayWindow() async {
    try {
      await windowManager.close();
    } catch (_) {
      if (mounted) {
        Navigator.of(context).pop();
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      backgroundColor: Colors.transparent,
      body: IgnorePointer(
        ignoring: true,
        child: LayoutBuilder(
          builder: (context, constraints) {
            final fallbackTop = _clampTop(
              constraints.maxHeight * _laneFactor(),
              constraints.maxHeight,
            );
            return AnimatedBuilder(
              animation: _controller,
              builder: (context, child) {
                final items = _barrageItems.isEmpty
                    ? <_BarrageItemLayout>[
                        const _BarrageItemLayout(
                          rowTop: 0,
                          spawnOffsetX: 0,
                          endExtra: 0,
                          initialProgress: 0,
                          speedFactor: 1,
                        ),
                      ]
                    : _barrageItems;
                final barrageItems = List<Widget>.generate(items.length, (
                  index,
                ) {
                  final item = items[index];
                  final rowTop = _barrageItems.isEmpty
                      ? fallbackTop
                      : _clampTop(item.rowTop, constraints.maxHeight);
                  final startX = _startX + item.spawnOffsetX;
                  final endX = _endX - item.endExtra;
                  final baseProgress =
                      item.initialProgress +
                      (1 - item.initialProgress) * _controller.value;
                  final easedProgress =
                      1 -
                      math.pow(1 - baseProgress, item.speedFactor).toDouble();
                  final x = startX + (endX - startX) * easedProgress;
                  final alignedX = _alignToPixel(x, _devicePixelRatio);
                  final alignedTop = _alignToPixel(rowTop, _devicePixelRatio);
                  return Positioned(
                    left: alignedX,
                    top: alignedTop,
                    child: _barrageBubbles[index],
                  );
                });
                return Stack(children: barrageItems);
              },
            );
          },
        ),
      ),
    );
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  double _alignToPixel(double value, double devicePixelRatio) {
    assert(devicePixelRatio > 0, 'devicePixelRatio must be positive');
    return (value * devicePixelRatio).roundToDouble() / devicePixelRatio;
  }
}

class _BarrageItemLayout {
  const _BarrageItemLayout({
    required this.rowTop,
    required this.spawnOffsetX,
    required this.endExtra,
    required this.initialProgress,
    required this.speedFactor,
  });

  final double rowTop;
  final double spawnOffsetX;
  final double endExtra;
  final double initialProgress;
  final double speedFactor;
}

class _BarrageBubble extends StatelessWidget {
  const _BarrageBubble({required this.text, required this.textStyle});

  final String text;
  final TextStyle textStyle;

  @override
  Widget build(BuildContext context) {
    return DecoratedBox(
      decoration: BoxDecoration(
        color: const Color(0x24000000),
        borderRadius: BorderRadius.circular(12),
        border: Border.all(color: const Color(0x33FFFFFF)),
      ),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 8),
        child: Text(text, style: textStyle, maxLines: 1),
      ),
    );
  }
}
