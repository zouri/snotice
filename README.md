# SNotice

桌面通知服务。Rust 常驻进程接收 HTTP、MCP、UDP 组播和 MQTT 消息，投递系统通知和桌面特效。macOS 常驻进程使用 AppKit，Windows 和 Linux X11 使用 GPUI 绘制浮窗。设置与日志共用按需启动的 GPUI 子进程，关窗后退出。

完整桌面端最低支持 macOS 13，Windows x64 和 Linux 桌面端处于实验阶段。支持 Codex Hooks 通知，以及实验性的 OpenCode 和 DeepSeek Harness 接入。权限请求由来源 Agent 处理。

## 构建与启动

使用 rustup，在仓库根目录运行 Cargo。开发环境和 CI 共用 [rust-toolchain.toml](rust-toolchain.toml) 固定的 Rust、rustfmt 和 Clippy。平台能力、配置迁移和验证步骤见[跨平台开发与迁移](docs/platforms.md)。

规则校验、模板、通知参数和配置文件写入属于独立的 `snotice-core`。在 macOS、Windows 或 Linux 上可用 Rust 2024 工具链运行 `cargo test --locked -p snotice-core`，不需要 GPUI 或 Xcode。Linux 桌面端另需以下依赖。

### Linux（实验）

在 Ubuntu 24.04 桌面环境中安装依赖后构建：

```sh
sudo apt install build-essential pkg-config libasound2-dev libssl-dev libfontconfig1-dev libwayland-dev libxkbcommon-x11-dev libxcb1-dev libx11-xcb-dev libvulkan-dev sound-theme-freedesktop zenity xdg-utils
cargo build --locked -p snotice
./target/debug/snotice
```

需要 Vulkan 驱动、会话 D-Bus、桌面通知服务和 StatusNotifierItem 托盘宿主。GNOME 可能需要启用 AppIndicator 扩展。登录启动引用当前可执行文件，移动文件后需重新启用。

- X11：支持全局快捷键，透明效果需支持 ARGB、Shape 和合成管理器。显示目标按 X11 Screen 区分，同一 Screen 上的多个物理显示器视为一个桌面。可设 `SNOTICE_REDUCE_MOTION=1` 减少动态效果。
- 原生 Wayland：支持托盘、设置、系统通知、提示音和网络触发；暂不提供全局快捷键及透明浮窗。含不支持效果的组合会在投递前整体拒绝。
- 配置默认位于 `~/.config/net.zouri.snotice/config.json`，自定义提示音位于 `~/.local/share/net.zouri.snotice/Sounds`，遵循 XDG 目录设置。

### Windows x64（实验）

在安装了 Rust MSVC 工具链、Visual Studio C++ 构建工具和 Windows SDK 的开发环境中运行：

```powershell
cargo build --locked -p snotice
Start-Process .\target\debug\snotice.exe
```

左键打开托盘图标对应的设置窗口，右键可暂停、静音或退出。Windows 使用系统托盘通知，是否展示取决于系统通知设置。支持全局快捷键、当前用户登录启动和提示音素材管理。自定义声音复制到 `%LOCALAPPDATA%\net.zouri.snotice\Sounds`，配置位于 `%APPDATA%\net.zouri.snotice\config.json`。实验性支持全屏闪光、边缘灯效、弹幕和四个内置透明动画，透明窗口需要 DirectComposition。Windows 暂不支持自定义 MOV，包含这类素材的组合会在投递前整体拒绝。

### macOS

需要 Xcode 和 macOS SDK。在仓库根目录执行：

```sh
sh package.sh
open dist/SNotice.app
```

产物为本地临时签名的 `dist/SNotice.app` 和 `dist/SNotice.zip`，未经公证。首次使用系统通知需授权。登录启动使用 macOS 13+ 的 SMAppService，建议先将应用移到“应用程序”，再从设置启用。

## 桌面打包

在目标系统上构建当前架构的 Release 包。默认输出到 `dist/`，设置 `SNOTICE_DIST_DIR` 可使用独立输出目录。

| 系统 | 命令 | 产物 |
| --- | --- | --- |
| macOS 13+ | `sh package.sh` | `SNotice.app`、`SNotice.zip` |
| Windows x64 | `pwsh -File packaging/windows.ps1` | `SNotice-<版本>-windows-x64.zip` |
| Ubuntu 24.04 amd64 / arm64 | `sh package.sh` | `snotice_<版本>_<架构>.deb` |

Windows 需要 PowerShell 7 和带有 `fxc.exe` 的 Windows SDK。便携包解压后运行 `SNotice.exe`，启用登录启动前先把它放到固定目录。Linux 除上述构建依赖外还需安装 `dpkg-dev desktop-file-utils`，使用 `sudo apt install ./dist/具体文件名.deb` 安装本地包。

打包脚本解包后运行 `--version`，不启动服务。每个归档附带同名 `.sha256` 文件。在产物目录中，macOS 可用 `shasum -a 256 -c SNotice.zip.sha256`，Linux 可用 `sha256sum -c 文件名.deb.sha256`，Windows 可用 `Get-FileHash` 对照校验。校验值用于检查文件完整性，不代表发行者签名。

## 自动发布

将根目录 `Cargo.toml` 的应用版本设为 `X.Y.Z`，同步并提交 `Cargo.lock` 和待发布代码。推送对应的 `vX.Y.Z` 标签后，GitHub Actions 会在三端测试、打包和校验通过后，自动发布到 [GitHub Releases](https://github.com/zouri/snotice/releases)。

发布附件包括 macOS Apple Silicon 的 DMG 和 ZIP、Windows x64 的安装程序和便携 ZIP、Ubuntu 24.04 amd64 的 DEB，以及每个文件的 SHA-256 和汇总清单 `SHA256SUMS`。手动运行 SNotice 工作流只预演打包，不发布。详见[发布与故障处理](docs/release.md)。

## 接口

默认监听 `127.0.0.1:38761`。端口被占用时启动失败，请先退出占用端口的实例。

```sh
curl http://127.0.0.1:38761/api/status
# 将 ID 换成已创建的 HTTP 触发器编号，字段需与触发器定义一致
curl http://127.0.0.1:38761/api/hooks/ID -H 'Content-Type: application/json' \
  -d '{"project":"SNotice","version":"1.2.0"}'
```

`GET /api/status` 和 MCP 的 `snotice_get_status` 都返回 `capabilities`。例如，原生 Wayland 会话返回：

```json
{"session":"wayland","effectIds":[0,4],"globalShortcuts":false,"customMovies":false,"overlays":false,"notificationDuration":false,"loginStartup":true,"reducedMotionSource":"none"}
```

`effectIds` 对应触发器的效果编号：0 系统通知、1 边缘闪光、2 全屏闪光、3 弹幕、4 提示音、5 动画。它表示当前桌面后端支持的功能，不代表用户已启用通道、系统已授权或素材存在。触发时先过滤关闭的通道，再检查剩余组合；若含不支持的效果，整组返回 501，不投递其中任何一项。

覆盖层类别为 `flash_full`、`flash_edge`、`barrage`。边缘效果可选 sweep、pulse、dual、dash、corner、rainbow。显示位置可选 primary、cursor、all。同类动画相互替换，不同类别可同时显示。

`POST /api/mcp` 接收单次 JSON-RPC 请求，支持 initialize、ping、notifications/initialized、tools/list 和 tools/call。工具定义以当前会话的 `tools/list` 为准；不支持浮窗时会从 [tools.json](src/tools.json) 的基础定义中移除相关参数，并要求系统通知填写正文，不提供 SSE 会话。

## Agent 接入范围

在「设置 → 服务设置 → AI Agent」分别管理各来源。需要开启 HTTP 服务并允许回环访问。每个来源的每种事件对应一个普通 HTTP 触发器，可在「我的触发器」独立设置效果。卸载保留触发器。不支持 Claude Code。详见[事件模型](docs/agent-hooks.md)。

| 来源 | 本轮结束 | 等待授权 | 接入方式 |
| --- | --- | --- | --- |
| Codex | Stop | PermissionRequest | 一键接入后在 Codex 审核 |
| OpenCode（实验） | session.execution.succeeded | permission.asked | 写入用户级插件 |
| DeepSeek Harness（实验） | Stop | 不支持 | 生成独立配置，手动挂载 |

### 点击通知返回终端（macOS）

在「设置 → 服务设置 → AI Agent」打开「点击 OpenCode 和 DeepSeek Harness 通知返回来源终端」（默认开）。需运行打包的 SNotice.app。此设置只影响系统通知，不改变 Codex 的独立跳转设置。

- Apple Terminal：按终端设备（TTY）查找窗口和标签页。iTerm2、Ghostty 还尝试选中对应的分屏。首次点击时 macOS 可能请求“自动化”权限；可在「系统设置 → 隐私与安全性 → 自动化」调整。SNotice 只请求选择窗口、标签页和分屏，不执行终端命令。
- 无授权、标签页已关闭、没有匹配的 TTY 或使用 VS Code、WezTerm 时，只尝试激活识别到的终端应用。终端进程已退出或来源不明时不跳转，不重开应用。
- 请从本机交互终端启动 Agent。OpenCode 建议使用 `opencode run --standalone`。共享后台服务、远程会话和 tmux 等复用器不一定能关联到当前客户端，无法保证精确跳转。

在 Ghostty、iTerm2、Apple Terminal 各自的终端里，从仓库根目录运行 `./tests/terminal_jump.py`。按提示切换窗口、标签页或分屏并点击通知正文。默认模拟两种 Agent 的 Hook 输入，使用真实打包应用和系统通知；加 `--real` 可运行真实宿主。详见[手动跳转验收](docs/agent-hooks.md#手动跳转验收)。

### OpenCode

点「一键接入」写入 `~/.config/opencode/plugins/snotice.js`（设置了 `XDG_CONFIG_HOME` 时使用该目录下的 `opencode/plugins`），然后重载 OpenCode 服务。旧插件如在独立模式下漏报结束通知，点「修复」后重新加载。插件针对 [OpenCode 2.6.7 服务端插件接口](https://opencode.ai/docs/build/plugins/server/)，需能加载 `@opencode/plugin`。仅通知当前工作目录和工作区的事件，子会话成功、失败和中断不触发本轮结束。已写入不代表插件已加载。遇到同名非托管文件或手动修改过的插件时，SNotice 拒绝覆盖或删除。

### DeepSeek Harness

以 DeepSeek Harness 0.4.0-rc.2 的 headless 配置为例（其他配置需将 headless 换成实际的 profile 名）：

1. 安装与宿主版本匹配的 [dsh-hooks-codex](https://github.com/deepseek-ai/deepseek-harness/blob/master/packages/experimental/hooks-codex/README.md) 桥接包：`dsh plugin --profile headless add @deepseek-ai/dsh-hooks-codex@0.4.0-rc.2`，此管理命令需要 pnpm。
2. 点「生成配置」，再点复制图标。生成的 `deepseek-harness-hooks.json` 与 SNotice 配置文件同目录，不使用 Codex 的文件。
3. 将复制的完整列表项追加到 `$DSH_HOME/profiles/headless/cordis.patch.yml`（默认 `~/.dsh/profiles/headless/cordis.patch.yml`），重启宿主。若之前复制过没有 `insert` 的片段，请替换原片段，不要重复添加。

```yaml
- insert:
    - id: snotice-hooks
      name: '@deepseek-ai/dsh-hooks-codex'
      config:
        configPath: "/absolute/path/deepseek-harness-hooks.json"
```

生成文件不等于已挂载。卸载时也需从宿主移除上面的挂载项。桥接包不支持授权事件，不使用工具调用代替授权请求。

## Codex Hooks

### 一键接入

在「设置 → 服务设置 → AI Agent → Codex Hooks」点「一键接入」。SNotice 会将当前可执行文件的绝对路径写入用户级 `$CODEX_HOME/hooks.json`（默认 `~/.codex/hooks.json`），并在「我的触发器」中创建「Codex · 本轮执行结束」和「Codex · 正在等待授权」两个 HTTP 触发器。默认使用系统通知，可分别编辑效果。请在 Codex CLI 的 `/hooks` 中审核并信任新增命令；「已接入」只表示配置已写入。

接入、修复和卸载均保留其他命令，不修改项目配置、`config.toml` 或 Codex 的信任记录。原文件存在时，修改前在同目录保存 `hooks.json.snotice-*.bak`。移动应用后可重新进入服务设置点「修复」。卸载只移除带 SNotice 托管标记的命令，保留通知触发器，重新接入时复用。已有手动接入的用户请避免重复注册同一事件。

### 返回 Codex

旧版用户请从「服务设置 → AI Agent」点「修复」，在 Codex CLI 的 `/hooks` 中审核改动。即使尚未修复，旧版 `--review` 命令也只触发通知，不等待或输出审批决定。SNotice 不接收用户的授权操作，权限请求始终交由 Codex 及其已有策略处理。

托管 Hooks 只监听 `Stop` 和 `PermissionRequest`。修复会移除旧版托管的状态上报命令，保留用户自己的 Hooks。

### 通知策略

在「服务设置 → AI Agent」调整，自动和手动接入都生效。等待授权不聚合，也不受智能免打扰限制；暂停、触发器开关和通道开关仍然有效。

- **通知聚合**（默认开）：触发器、事件、来源和通知字段相同的消息在 2 秒内只投递一组效果。系统通知和弹幕显示合计条数。
- **智能免打扰**（macOS，默认关）：投递时若 Codex 桌面应用在前台，或能通过 `TERM_PROGRAM` 识别的来源终端在前台，则不播放该组效果。支持 Apple Terminal、iTerm2、Ghostty、WezTerm、VS Code。按应用识别，不区分同一应用内的标签页或窗口；未识别来源时只检查 Codex。
- **点击系统通知切回 Codex**（macOS，默认开）：使用打包的 SNotice.app 时，点击系统通知只激活 Codex App，不指定会话。

### 手动接入

1. 启动新版 SNotice，保持本机 HTTP 服务开启。在「我的触发器」中新建 HTTP 触发器，选择系统通知、边缘闪光、提示音等效果。最简单的配置不需要字段，正文直接写「Codex 本轮执行结束」。
2. 如需动态正文，添加文本字段 `project`（示例：SNotice）和 `message`（示例：本轮执行结束），正文填写 `{project}：{message}`。还可以添加 `agent`（Codex）和 `event`（下表中的事件值）。命令只发送触发器已声明的这四种字段，项目名取自工作目录末级名称，不发送完整路径、对话或命令。
3. 将下面的配置合并到 `~/.codex/hooks.json`（或 `$CODEX_HOME/hooks.json`）已有的 `hooks` 中，保留其他规则。将 `TURN_ID` 和 `AUTH_ID` 替换为触发器 URL 中 `/api/hooks/` 后的编号。可以共用一个带 `message` 的触发器，也可以分别配置不同效果。示例使用 macOS 应用路径，其他安装方式请改成实际可执行文件的绝对路径。
4. 按 [Codex Hooks 文档](https://developers.openai.com/codex/hooks/) 在 Codex CLI 的 `/hooks` 中审核并信任新增命令。不要在多个配置源重复注册。

```json
{
  "hooks": {
    "Stop": [
      {"hooks": [{"type": "command", "command": "/Applications/SNotice.app/Contents/MacOS/snotice agent-hook codex TURN_ID", "timeout": 3}]}
    ],
    "PermissionRequest": [
      {"hooks": [{"type": "command", "command": "/Applications/SNotice.app/Contents/MacOS/snotice agent-hook codex AUTH_ID", "timeout": 3}]}
    ]
  }
}
```

| Codex Hook | event | message |
| --- | --- | --- |
| Stop | turn_end | 本轮执行结束 |
| PermissionRequest | permission_request | 正在等待授权 |
| SessionStart | session_start | 会话开始 |
| UserPromptSubmit | running | 执行中 |
| SubagentStop | subagent_stop | 子 Agent 已停止 |
| Interrupt | interrupt | 本轮已中断 |
| SessionEnd | session_end | 会话结束 |

在终端模拟一次事件（会实际投递，先替换编号）：

```sh
printf '%s' '{"hook_event_name":"Stop","cwd":"/tmp/SNotice"}' | /Applications/SNotice.app/Contents/MacOS/snotice agent-hook codex TURN_ID
```

`Stop` 不代表任务成功。上述手动命令只通知，不批准、拒绝或阻止操作。失败时仅向 stderr 输出诊断并以 0 退出。命令与常驻进程须使用同一配置和固定端口；仅连接回环地址，通配监听自动转为本机回环，不支持仅绑定局域网地址。排查时可查看 SNotice 请求日志。

## 自定义触发器

从菜单栏打开「设置」，在「我的触发器」中点加号选择 HTTP、局域网组播、MQTT 或快捷键。系统通知、边缘闪光、全屏闪光、弹幕、提示音、动画特效可多选。详情页的本机测试会实际投递通知，但不会向设备发送网络消息。

「动画特效」可选择内置的赤焰超跑、水晶飞龙、皇冠宝箱或星旋召唤门。每个触发器可选底部居中（默认）、左下角、右下角、屏幕居中或自定义。大小滑块按屏幕可用高度的 10% 至 100% 调整（默认 42%），动画等比缩放，不超出可用宽度。[内置动画来源与许可](assets/effects/CREDITS.txt)

选择「自定义」后，拖动预览区里的动画可调整位置，拖动边框四角可等比缩放。「自动吸附」默认开启，开关状态随触发器保存。开启时，动画靠近屏幕中线或边缘会自动吸附并显示对齐辅助线，继续拖远即可脱离。关闭后可自由拖动。滑块和输入框始终可用于精确微调。

预览与水平位置、垂直位置、动画大小的滑块和输入框实时同步。水平位置从左到右、垂直位置从上到下，范围均为 0% 到 100%，默认各为 50%（居中）。位置按每块屏幕上动画可移动的距离计算，调到两端时画面仍完整可见。

不透明度可调至 0%（完全透明）至 100%（保留素材原有透明度，默认）。播放次数为 1 至 10 次（默认 1 次），播放速度为 50% 至 200%（默认 100% 原速）。次数大于 1 时，可用「播放间隔」滑块设置两次播放之间的等待时间（0 至 10 秒，步长 0.1 秒，默认连续播放）。间隔不受播放速度影响。

「单独预览」按当前设置播放。动画静音，重复播放不会重复触发提示音等其他效果。点击「停止」或触发新动画会中断当前播放及等待。

「导入透明视频」接受带 Alpha 通道的 MOV（例如 HEVC Alpha 或 ProRes 4444），最长 30 秒、最大 200 MB、宽高各不超过 4096 像素。文件复制到 `~/Library/Application Support/net.zouri.snotice/Effects/`，可在其他触发器中复用。

全局快捷键使用一个英文字母或数字，搭配 Ctrl、Alt、Meta 中的至少一个，可加 Shift。新录入的组合键按 `Ctrl+Alt+Shift+Meta` 的顺序保存修饰键。例如 `Alt+Meta+N` 在 macOS 上显示为 `⌥⌘N`，Windows 上为 `Alt+Win+N`，Linux X11 上为 `Alt+Super+N`。原有符号格式仍可读取，不会因打开设置而改写。

手动编辑配置时，文本格式不区分大小写和修饰键顺序，允许使用 Control、Option、Command、Cmd、Win、Super 等名称。同一组合键不能被两个已启用的触发器占用。关闭设置窗口不影响已注册的快捷键，停用或删除触发器会释放组合键。原生 Wayland 暂不注册全局快捷键。

网络触发器可定义文本、数字或布尔字段、示例值和可选默认值，用 `{字段名}` 组合通知内容。保存后在详情页复制地址和示例。

- HTTP 使用 `POST /api/hooks/{id}`。请求体是 JSON 对象，拒绝未知字段、类型不符和缺失必填值。暂停时返回 409。服务设置中的 HTTP 开关同时控制HTTP 触发器、状态查询和 MCP 监听。
- 「服务设置」可添加多个组播地址、多个外部 MQTT 服务器。同一服务的触发器共享连接；先解绑触发器再删除服务。每个数据报或发布消息对应一个 JSON 对象。每个输入每秒最多接收 8 条，超出丢弃。
- 内置 MQTT 默认关闭，仅本机监听。修改同端口的认证或监听范围前先关闭服务。局域网模式要求用户名和密码，传输未加密，仅在可信网络使用。内置服务密码保存在权限为 0600 的配置文件中，不要分享该文件。
- 请求日志记录来源、路径或主题、状态和耗时，不保存消息正文。菜单栏可暂停接收或静音。

## 网络服务

- 组播使用系统默认 IPv4 接口，各地址有独立的来源 IP/CIDR 白名单。组播没有身份认证，只在可信局域网启用，建议缩小到具体设备 IP。
- 外部 MQTT 支持主题通配符 `+`、`#`，订阅 QoS 1，跳过带 RETAIN 或 DUP 标记的消息，断开后每 5 秒重连。使用 `mqtts://主机:8883` 启用 TLS。
- 需要账号时，在启动常驻进程前设置 `SNOTICE_MQTT_USER`、`SNOTICE_MQTT_PASSWORD` 和 `SNOTICE_MQTT_BROKER`。最后一项必须和面板中的完整地址相同，防止切换服务器后误发凭据。密码不写入配置；建议只在 TLS 下使用账号。

## 素材管理

新触发器默认使用内置的「清铃」。在提示音列表中还可选择「水滴」或「上行」。这三种声音由 Rust 直接合成，不依赖系统音效文件，迁移配置时不需要另外复制。系统通知本身的提示声仍由系统管理。

三个平台共用提示音库实现。可试听系统提示音、导入自定义音频（最多 20 MB）、重命名、定位文件、移到回收站，以及在波形上选择播放区间。支持 WAV、AIFF、MP3、FLAC、Ogg Vorbis 和 M4A（AAC/ALAC），具体取决于文件编码。裁剪不会改写音频，重命名不会改变触发器引用的文件名。

每个素材目录中的 `.snotice.json` 保存显示名称和裁剪区间。macOS 首次打开已有素材库时会读取旧扩展属性，无需重新导入。备份或移动素材库时请连同隐藏文件一起复制。已选择的系统提示音和自定义提示音保留原文件名。若目标系统缺少所选音频，触发器会在投递前拒绝整组通知，HTTP 返回 422。可改用内置提示音，或在迁移音频前先关闭提示音通道。

macOS、Windows 和 Linux X11 均可预览内置动画。自定义透明 MOV 的导入和管理仅限 macOS。

替换自定义动画会保留素材 ID，引用它的触发器会使用新视频。

素材旁会列出引用它的触发器，包括已暂停的触发器。删除前需要先更换或取消对应效果并保存。动画的位置、大小、速度等播放参数仍按触发器独立设置。

## 配置

在「通用设置」管理闪屏、弹幕、动画特效、声音开关和显示位置，在各触发器内配置通知效果。网络监听统一在「服务设置」管理。

升级前请从配置文件中删除旧的顶层 `multicast`、`mqtt` 和 `previewSeconds` 字段，否则配置无法加载。组播和 MQTT 连接由 `services` 管理。原 `POST /api/notify` 返回 404，请创建 HTTP 触发器并更新调用地址和请求字段。

macOS 设置保存到 `~/Library/Application Support/net.zouri.snotice/config.json`。界面可调整通知通道、特效、显示位置和预览时间。日志只保留最近 1000 条请求摘要，不落盘。

退出应用后可在 JSON 中设置 `bind` 和 `allow`，例如：

```json
{"bind":"127.0.0.1:38761","allow":"127.0.0.1,::1"}
```

可用 SNOTICE_CONFIG 指定独立配置文件。SNOTICE_BIND、SNOTICE_ALLOW、SNOTICE_SOUND、SNOTICE_FLASH、SNOTICE_BARRAGE 仅覆盖当次运行。白名单为逗号分隔的 IP 或 CIDR，按 TCP 对端校验。服务没有 TLS 或令牌认证，不要直接暴露公网。

[架构说明](docs/architecture.md)
