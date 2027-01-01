# 多 Agent Hooks 接入设计

当前实现 Codex、OpenCode 和 DeepSeek Harness，不支持 Claude Code。后两者为实验性接入，文件已写入不代表宿主已加载。安装步骤见 [README](../README.md#agent-接入范围)。

## 职责边界

SNotice 只把外部事件转换成桌面提醒。接入助手只在用户操作时写入、修复、移除自身配置，不安装依赖、不管理信任记录、不轮询会话。通知不批准、拒绝或执行任何操作；点击只返回已知应用或用户主动开启的终端位置。

新增来源优先直接配置普通 HTTP 触发器；需要原生命令时在 `core/src/agent/event.rs` 补充映射和字段测试。需要插件时提供轻量适配或外部桥接模板，不引入动态插件运行时，不向通知引擎添加宿主事件分支。仅接受明确的原生事件，不分析对话或持续跟踪任务。

## 来源和能力

统一事件语义，不强求三者采用相同的配置文件或接入方式。OpenCode 采用 2.6.7 插件接口，DeepSeek Harness 需要宿主显式挂载。

| 来源（机器名） | 接入方式 | 本轮结束 turn_end | 请求授权 permission_request |
| --- | --- | --- | --- |
| Codex（codex） | 用户级命令 Hooks | Stop | PermissionRequest |
| OpenCode（opencode） | 使用用户级插件 | session.execution.succeeded | permission.asked |
| DeepSeek Harness（deepseek-harness） | 使用实验性 dsh-hooks-codex 桥接包 | Stop | 该桥接包不支持，不注册 |

- **Codex**：沿用 $CODEX_HOME/hooks.json（默认 ~/.codex/hooks.json），不修改 config.toml 或信任记录。接入后仍由用户在 /hooks 审核。
- **OpenCode**：在用户插件目录生成独立的 snotice.js。通过 ctx.event.subscribe 订阅两种事件，查询会话并检查目录和工作区，排除子会话的结束事件。独立模式结束时会终止异步子进程，因此使用 spawnSync 分参数调用本机可执行文件，超时 1 秒，不拼接 shell 命令。仅传事件名和工作目录，卸载插件实例时停止订阅。
- **DeepSeek Harness**：桥接包需要宿主挂载并指定 configPath。设置页生成文件并提供 cordis.patch.yml 的 insert 列表项，不自动安装插件或修改宿主配置。裸 name/config 列表项不会在 headless 中新增插件。使用独立配置和来源标识，不复用用户的 Codex 文件。PreToolUse 表示工具即将调用，不等同于用户需要授权。

## 统一事件模型

在 snotice-core 中定义 AgentId（Codex、OpenCode、DeepSeekHarness）和 EventKind。映射按来源白名单解析，不能只凭同名 Stop 判断来源。能力表同时用于安装、运行时校验和界面展示；不支持的事件不生成规则，未知事件不投递。

| 稳定事件值 | 含义 | 投递策略 |
| --- | --- | --- |
| turn_end | 本轮执行结束，不保证任务成功或会话结束 | 普通提醒，可聚合 |
| permission_request | 正在等待授权，不代表请求一直有效 | 立即提醒，不聚合、不做前台抑制 |

手动接入和托管接入遵循同一张事件表。事件不是会话状态，不从正文推断结果，不代替 Agent 审批或回答问题。

1. normalize(agent, input) 产出 AgentEvent { agent, kind, project }。项目取工作目录末级名称，缺失时用来源显示名。插件只传必要字段。
2. fields(event, rule) 仅投影规则声明的 agent、event、project、message，复用 checked_fields。message 来自固定文案。请求和日志不含提示词、会话 ID、完整路径、工具参数、对话或模型输出。
3. delivery_policy(agent, kind, desktop, config, source_pid) 计算聚合、前台抑制和点击目标。来源与类型不从可编辑的模板或正文反推。

以下是 OpenCode 请求授权的预期投影（规则声明全部四个字段时）：

```json
{"agent":"OpenCode","event":"permission_request","project":"demo","message":"正在等待授权"}
```

默认每个已验证的来源与事件组合复用或创建一个普通 HTTP 触发器，只声明 project、message。用户可独立修改效果、暂停或测试。

## 运行路径

沿用[进程架构](architecture.md)，不新增监听器、托盘或会话数据库。

1. 命令 Hooks 或插件适配器调用 snotice agent-hook <agent> [--managed] <id>。src/main.rs 在配置锁和桌面初始化前分流，src/agent.rs 限制 stdin 为 1 MiB，归一化后读取配置并投影。托管 ID 校验来源和事件。
2. 复用回环 POST /api/hooks/{id}，使用 X-SNotice-Agent: opencode 和 X-SNotice-Event: permission_request 等成对请求头。回环连接、写入和读取状态共用 500 ms 预算，stdout 为空，不返回审批决定或阻断码。
3. 父进程仅对无 Origin 的回环请求解释元数据，保留访问控制。成对请求头重复、缺项或组合无效时拒绝本地 Agent 请求。普通 HTTP 流程不变。元数据不是身份凭证，不能指定任意可执行文件或跳转 URL。
4. 复用 render 和 fire_batch。分组键为 (触发器 ID, AgentId, EventKind, 来源终端, 已投影字段)。沿用固定 2 秒窗口、最多 64 组，投递时重读配置。所有提醒遵守暂停和通道开关。
5. 保留 codexGroup、codexQuiet、codexJump。新增来源不聚合、不抑制前台提醒。macOS 的 terminalJump 默认开启，独立于 codexJump。平台能力由 Desktop 表达，OS 调用留在 src/platform。

## macOS 终端定位

OpenCode 和 DeepSeek Harness 启用 terminalJump 时，短命令发送 X-SNotice-Source-Pid。只有无 Origin 的回环 Agent 请求可传递这个提示，重复或无效值不跳转。父进程只在系统通知投递前解析来源，校验 PID 对应当前 SNotice 可执行文件，沿最多 32 层祖先进程查找已知终端。默认不解析 TTY，也不执行 AppleScript。来源仅在进程内按通知 UUID 保存，点击后消费，超时清理。没有会话标题匹配、命令注入或任意 URL 跳转。

只有同时启用 terminalJump 和 terminalPreciseJump（默认关闭）才会记录来源控制 TTY，点击时用终端脚本字典匹配 /dev/ttys 加数字的设备名。Apple Terminal 选择窗口和标签页；iTerm2、Ghostty 还选择会话或分屏。拒绝自动化、设备不匹配、WezTerm 和 VS Code 均只尝试激活原有应用实例。无终端祖先则无动作。仅能追溯实际执行 Hook 的本地进程，不能从独立的 OpenCode 服务端反推出远端客户端。

## 配置管理与验收

- 设置子进程通过 src/panel.rs 发送 ["agent", "opencode", "install"] 等请求，沿用 status / install / remove。父进程负责解析路径和管理文件，子进程不指定命令或路径。区分未接入、已配置、需要修复、存在冲突和配置异常；配置写入不代表已加载或已收到事件。
- 保留 codex_turn_、codex_auth_ 及已有规则。新增来源使用独立 ID 前缀。修复不覆盖用户的模板、效果、媒体或开关。备份、写前比较、原子替换和失败回滚按来源独立执行。卸载只删除可确认归属的托管内容，保留触发器和用户修改。
- 运行 `python3 tests/codex_notification.py` 验证 Codex 原生审批流程。构建后运行 `python3 tests/agent_notification.py target/debug/snotice` 验证三种来源的回环请求与字段投影。宿主联调另需逐来源验证正常结束、授权、子任务、失败、中断和未知事件。验证同一规则下不同来源不合并、授权即时投递、缺失能力不建规则、stdout 为空、不泄露原始输入。
- 在临时目录验证重复安装、应用移动后修复、单方卸载、并发修改和写入失败回滚。测试不接触真实用户配置或登录项。

协议参考：[Codex Hooks](https://developers.openai.com/codex/hooks/)、[OpenCode 插件](https://opencode.ai/docs/plugins/)、[OpenCode API](https://opencode.ai/docs/build/api)、[DeepSeek Harness 桥接包及限制](https://github.com/deepseek-ai/deepseek-harness/blob/master/packages/experimental/hooks-codex/README.md)。

## 宿主端到端测试

在 macOS 桌面会话中先运行 `cargo build --locked -p snotice`。测试使用临时用户目录和本地脚本化模型响应，不访问真实模型。宿主执行文件操作，回环代理转发通知到真实 SNotice 父进程并检查弹幕投递结果和字段。会短暂显示测试弹幕，不验证系统通知中心权限。

- OpenCode 2.6.7：`python3 tests/agent_hosts.py opencode` 验证文件复制和一次结束通知。`python3 tests/agent_hosts.py opencode-ask` 验证授权请求、非交互拒绝后文件未写入以及随后的结束通知。
- DeepSeek Harness：将 `@deepseek-ai/dsh@0.4.0-rc.2` 和 `@deepseek-ai/dsh-hooks-codex@0.4.0-rc.2` 安装到同一个独立 npm 目录。运行 `DSH_BIN=/绝对路径/node_modules/.bin/dsh python3 tests/agent_hosts.py dsh`，验证 headless 挂载、文件复制和单次结束通知。

### 手动跳转验收

在每个目标终端中分别运行一次。先准备另一个窗口、同窗口的另一个标签页，以及 Ghostty 或 iTerm2 同一标签页内的另一个分屏。Apple Terminal 自动跳过独立分屏。

```sh
./tests/terminal_jump.py
```

默认用打包的 snotice 分别执行 OpenCode 和 DeepSeek Harness 的托管命令，模拟结束事件的 stdin，不需要安装 Agent。测试使用显式开启精确定位的临时配置、独立回环端口和真实系统通知，不修改用户的 Hooks。如果 dist/SNotice.app 不存在会运行 sh package.sh；源码更新后请自行重新打包。

1. 在原位置按回车，5 秒内切到提示的目标位置。点击标题含 Agent、场景和原 TTY 的测试通知正文，不点关闭按钮。
2. 核对窗口、标签页、分屏焦点是否全部回到原处。失败时手动切回原处再输入结果。不要在别的终端盲打。首次自动化授权完成后可按 r 重试。
3. y 表示准确返回；w、t、p 分别表示窗口、标签页、分屏选错；n 表示未收到横幅；c 表示点击无反应；s 跳过，q 退出。脚本按人工记录汇总，不把 HTTP 200 当作跳转成功。

单项复测及真实宿主示例（真实模式使用上一节的本地模型，不需要 API Key）：

```sh
./tests/terminal_jump.py --case pane --delay 8
./tests/terminal_jump.py --real --agent opencode
DSH_BIN=/绝对路径/node_modules/.bin/dsh ./tests/terminal_jump.py --real --agent dsh
```

每次运行生成一份仅当前用户可读的 `~/Library/Logs/SNotice/jump-*.log`，含时间、终端版本、启动 TTY、测试 PID、投递状态、匹配到的应用及设备、授权状态、点击回调和人工记录。先比对 tty 与 device，再看 resolved、clicked、active、exact。-1743 通常表示自动化被拒，-1712 表示终端响应超时。只有全部所选项人工通过才返回 0；失败或跳过返回 1，中途退出返回 130。

### macOS 系统通知验收

先在 macOS 上执行 `sh package.sh`。以下命令使用打包的 SNotice.app 和临时配置，向系统通知中心发送真实通知，最长停留 10 秒。首次运行时需在系统中允许通知。脚本不更改已有授权，也不操作登录项。

```sh
SNOTICE_TEST_NATIVE=1 python3 tests/codex_notification.py
SNOTICE_TEST_NATIVE=1 SNOTICE_TEST_STOP=1 python3 tests/codex_notification.py
SNOTICE_TEST_NATIVE=1 python3 tests/agent_hosts.py opencode
SNOTICE_TEST_NATIVE=1 python3 tests/agent_hosts.py opencode-ask
SNOTICE_TEST_NATIVE=1 DSH_BIN=/绝对路径/node_modules/.bin/dsh python3 tests/agent_hosts.py dsh
```

脚本检查宿主执行情况；展示和点击需人工确认。核对标题中的来源、项目名及正文。OpenCode 授权场景的本地模型延迟 5 秒结束，方便分别查看两条横幅。点击 Codex 横幅应激活 Codex 应用，不定位具体会话；OpenCode 和 DeepSeek Harness 从终端 A 启动后切到另一标签页 B，点击通知应仅激活终端应用，保持标签页 B，不申请自动化授权。精确定位用上一节脚本单独验证。首次测试可以加 `SNOTICE_TEST_WAIT=45` 延长测试进程寿命，便于处理自动化授权。测试日志中 terminal resolved 表示已找到应用，tty 表示识别到设备，active 和 exact 分别表示应用置前与脚本命中。关闭 terminalJump、拒绝自动化、来源终端退出时应分别验证不跳转、应用级回退和不重启。可用下列命令仅检查本机已安装应用的脚本语法（不发送 Apple 事件）：

```sh
xcrun swiftc src/platform/macos/TerminalTarget.swift tests/macos/terminal_target.swift -o /tmp/snotice-terminal-dictionary-test
/tmp/snotice-terminal-dictionary-test
```
