# SNotice 进程架构

同一份 snotice 可执行文件承担两个角色。父进程常驻，只有用户打开设置或日志时才启动子进程。

## 平台边界

- Cargo 工作区包含桌面应用 `snotice` 和独立库 `snotice-core`。核心不依赖 GPUI、原生编译脚本或系统事件循环，不允许 unsafe 代码。运行 `cargo test --locked -p snotice-core` 可单独验证。
- `core/src/hooks.rs` 负责模板、规则校验和效果参数生成；`core/src/notification.rs` 处理通知默认值和参数规范化。`core/src/shortcut.rs` 将录入、配置文本和旧版符号解析为同一个 `Shortcut`，用于重复检测和按桌面显示。平台模块仅将其映射到本地注册所需的键码。
- `core/src/storage.rs` 优先读取 SNOTICE_CONFIG，否则使用系统配置目录下的 net.zouri.snotice/config.json。写入使用同目录临时文件原子替换。
- `src/platform/mod.rs` 识别桌面会话，`core/src/desktop.rs` 定义能力及效果投递目标。编辑器、HTTP 状态和 MCP 工具描述共用这些能力。触发器与预览先按用户通道开关生成消息，再为整组消息构造 `Delivery`，全部通过后才并发投递。文件型提示音在预检时检查文件是否存在，缺失时返回 422。预检不保证解码、设备和运行时权限可用。
- `src/platform` 是桌面端原生调用入口。macOS 的 AppKit 绑定、Carbon 快捷键和 Swift 桥接代码集中在 `src/platform/macos`。托盘和窗口操作仍由主线程驱动。
- Windows 父进程在 GPUI 主线程创建隐藏的 Win32 窗口，复用消息循环处理托盘、Explorer 重启和全局快捷键。IPC 线程把注册请求同步交给窗口线程。设置子进程使用同一可执行文件和管道，不创建托盘或监听端口。
- Windows 使用 Shell_NotifyIconW 提交通知，提交成功不保证系统显示。

- Linux 父进程通过 ksni 提供 StatusNotifierItem 托盘，通过会话 D-Bus 调用桌面通知服务。X11 下单独的连接监听快捷键和 RandR 变化，事件通过现有命令队列交给主线程；Shape 空输入区让浮窗不拦截点击。关闭最后一个 GPUI 窗口会终止 X11 事件循环，因此空闲时取消映射并缩小窗口。Wayland 不注册全局按键，也不创建浮窗。设置子进程仅通过 IPC 触发通知和预览。

## 素材与播放

- `src/media` 统一实现导入、同名去重、素材索引、波形和非破坏性裁剪。原生文件选择器只返回音频路径。文件名是稳定 ID；设置子进程原子写入各目录的 `.snotice.json`，父进程只读。macOS 旧扩展属性仅在尚无对应记录时使用。
- `core/src/tones.rs` 统一解析 `builtin:`、`system:` 和 `custom:` 提示音 ID。`src/media/builtin.rs` 按需生成并缓存三段单声道 PCM；每次播放使用独立的读取位置。内置提示音不参与文件裁剪和重命名。
- 父进程的 `src/notification.rs` 将独立提示音交给 Rust 播放，系统通知自身的提示声仍由平台控制。预览和正式触发各有一个播放通道，rodio 输出流在所属线程存活至播放结束。进度和跳转相对裁剪起点。波形在设置子进程后台逐帧取各声道绝对值峰值，最多保留 16384 个采样点。
- Windows 和 Linux X11 内置动画由 `assets/effects/encode-webp.sh` 离线转码，嵌入可执行文件。`src/effects/movie.rs` 在后台顺序解码，用容量为两帧的队列限制预读，主线程按播放时钟更新纹理。macOS 使用原始 MOV。`tests/macos/AnimationMedia.swift` 检查四个内置 MOV 的缩略图既有透明像素也有可见像素。开发机 FFmpeg 9.0.2 的 `alphaextract,signalstats` 在四个文件第 1 秒均测得 0 至 255 的 Alpha，FFmpeg 不是运行时依赖；Windows 渲染仍需另行验证。

## 父进程

Codex、OpenCode 和 DeepSeek Harness 共用[多 Agent 事件模型](agent-hooks.md)。来源适配器只负责事件输入，通知仍由父进程投递。只接受本轮结束和请求授权，不管理会话、安装宿主、代替用户审批或执行终端命令。

- `core/src/agent/event.rs` 定义来源白名单和最小字段投影，`managed.rs` 负责托管规则，`policy.rs` 选择投递策略。通用策略和系统通知点击目标位于 `core/src/notification/policy.rs`；`src/hooks.rs` 统一校验触发器、通道及暂停状态后再执行前台抑制和批量投递。

- `src/server/agent.rs` 仅从无 Origin 的回环请求读取 Agent 元数据。`src/server/grouping.rs` 提供固定窗口聚合，每个 HTTP 实例最多维护 64 个待投递分组，按触发器、通知字段、来源和事件隔离。固定窗口结束后重新读取父进程配置，经 `hooks::fire_batch` 投递。聚合只在内存中生效，重启 HTTP 服务时未投递的分组不持久化。macOS 在主队列查询前台应用；Codex 系统通知携带激活标志，点击后按固定的 bundle ID 打开 Codex App。OpenCode 与 DeepSeek Harness 的短命令在回环请求头提供自身 PID。父进程在投递时检查可执行文件路径并解析进程祖先，在内存中按通知 UUID 暂存来源终端；不把 PID 或 TTY 放入系统通知 userInfo。点击后在主队列调用 src/platform/macos/TerminalTarget.swift 激活来源应用。只有显式启用精确定位时才解析 TTY 并在点击时尝试选择标签页。

- Agent 接入：设置子进程通过 `panel.rs` 的 `agent` 请求查询、接入或移除托管配置。常驻父进程在 `src/agent/integration.rs` 备份并原子更新文件，使用现有触发器保存流程。命令 Hooks 或 OpenCode 插件运行的 `agent-hook <agent>` 在锁定配置及初始化桌面之前分流，通知通过回环 HTTP 交给父进程投递。

- `src/main.rs` 在初始化 GPUI 前分流 macOS 父进程。`src/platform/macos/resident.rs` 运行 AppKit 的 NSApplication，启动完成后创建菜单栏并启动服务。菜单、快捷键和 IPC 命令异步投递到主队列，由 `resident_command` 处理。Windows 和 Linux 父进程仍由 GPUI 主线程执行相同的命令。macOS 只有 `--panel-child` 初始化 GPUI，父子进程仍共用同一可执行文件。
- macOS 常驻对照测试：`python3 tests/macos/resident_bench.py before/SNotice.app after/SNotice.app`。每次使用临时配置和独立回环端口，不打开设置。计时从创建进程前到读完首次成功的 `/api/status` 响应，不代表菜单首次可点击时间。两版各预热一次，再按 ABBA 顺序重复四组，比较就绪后 3 秒的 RSS 和物理内存占用中位数，最后各独立运行一次复测 30 秒空闲占用。
- src/server.rs 在专用线程运行 Tokio 和 Axum，负责访问控制、REST 和 MCP。通知参数由核心校验，实际投递交给平台层。
- src/triggers.rs 在父进程按需启动独立的 Tokio 工作线程，管理 IPv4 组播和 MQTT 订阅，不随 HTTP 重启。配置通过 panel.rs 传回父进程；连接状态变化只刷新已经打开的面板。网络触发器和快捷键共用通知校验、通道开关和投递流程。
- src/hooks.rs 调用核心渲染规则并并发投递组合效果。HTTP 使用 POST /api/hooks/{id}；设备消息按服务 ID 和主题匹配。src/triggers/services.rs 管理多组播及多外部 MQTT 服务，同一服务共享连接，修改配置时只重建受影响的工作任务。
- src/hotkeys.rs 管理全局快捷键（type 3），由父进程分别通过 macOS Carbon、Windows RegisterHotKey 或 X11 GrabKey 注册。按键事件使用空参数触发通知，不依赖 HTTP 或设置窗口。按平台键码计算变更，仅修改文本写法不会重新注册。保存时先注册新组合，写入成功后才释放旧组合；发生冲突或写入失败时撤销本次新增的注册。
- src/triggers/local.rs 在父进程使用独立运行时承载内置 MQTT Broker，默认关闭，不持久化 MQTT 消息。开启局域网监听需要认证；关闭时销毁运行时和客户连接。服务配置及触发器模板不通过 MCP 公开。
- Windows 和 Linux X11 通过 `core/src/effects.rs` 计算时序，`src/effects` 在父进程 GPUI 主线程按显示器管理透明窗口，绘制全屏闪光、边缘灯效、弹幕和内置动画。空闲窗口缩小并隐藏以保留事件循环。
- macOS 由 `src/platform/macos/Overlay.swift` 处理登录项、系统通知和全部桌面特效。父进程在主线程按通道和显示器管理 NSPanel，全屏闪光、六种边缘灯效和弹幕用 Core Animation，透明视频用 AVPlayerLayer。开启「减少动态效果」时改为静态边框或文字。各平台均同类替换、异类叠加，屏幕布局改变或停止时清空效果。
- macOS 的 src/platform/macos/AnimationLibrary.swift 解析内置和自定义动画 ID。设置子进程在主线程选取 MOV，后台校验并复制到应用支持目录。自定义位置编辑器在后台抽取最多 48 帧缩略图，由 GPUI 在设置窗口内循环绘制，拖动与滑块共用同一组百分比坐标。配置只记录本地素材 ID 和播放参数；「单独预览」与正式触发均由父进程在透明面板中使用 AVPlayerLayer 静音播放，停止、替换或播放结束时释放。
- src/prefs.rs 管理运行时配置、原子写入的 JSON 和内存日志。登录项状态由系统维护。

## 窗口子进程

GPUI 在窗口子进程直接绘制完整界面。src/workspace.rs 管理导航和窗口状态，src/workspace/ 下的 Rust 模块实现通用控件、触发器编辑与效果预览、服务管理和提示音裁剪。文本输入和颜色选择使用 gpui-component，图标编译进二进制。src/platform/macos/MediaBridge.swift 负责 macOS 文件选择、字体及动画信息查询；文件选择和 AppKit 操作在主线程执行，波形解码在后台执行。通道开关和屏幕位置由通用设置管理，网络监听由服务设置管理，通知效果由触发器管理。预览及本机测试通过 panel.rs 交给父进程执行，异步获取投递结果，避免系统授权弹窗阻塞 IPC。

src/panel.rs 以内部参数 --panel-child 启动同一可执行文件，通过继承的 stdin/stdout 交换逐行 JSON，不额外监听端口。stdout 专用于协议，诊断写入 stderr。配置保存、日志刷新与清空、预览请求交给父进程处理。重复打开时切换已有窗口。子进程关窗退出，父进程等待并回收。管道断开时子进程退出。

## 构建边界

Cargo 管理 Rust 依赖。macOS 下 build.rs 仅使用 swiftc 编译 Swift 桥接代码，AppKit 和 Carbon 由 Rust 直接调用，package.sh 组装应用、图标和 Info.plist，并进行本地签名。Bundle ID 为 net.zouri.snotice。Windows 下 build.rs 跳过原生编译，使用 Rust 的 Win32 绑定，Linux 使用 GPUI 的 X11 和 Wayland 后端。桌面 CI 包含三个系统，Linux 额外使用隔离的 Xvfb 测试快捷键冲突和释放。

### 发布产物

根包 Cargo.toml 是应用版本的唯一来源。MCP 响应和命令行通过 `CARGO_PKG_VERSION` 读取版本，打包脚本从 Cargo 获取同一版本，macOS 仅在暂存副本中替换 Info.plist 的版本字段。程序在初始化 GPUI 前处理 `--version`，可在无桌面会话的 CI 验证解包后的可执行文件，不触发托盘、监听端口或登录项操作。

`package.sh` 负责 macOS 和 Linux 的构建及暂存，具体流程位于 `packaging/`。macOS 使用 ditto 保留签名包结构；Linux 使用 dpkg-shlibdeps 解析二进制链接依赖，额外声明动态加载库和桌面工具。Windows 使用 PowerShell 7 生成便携 ZIP，WebP 动画已嵌入程序，无需复制原始 MOV。
