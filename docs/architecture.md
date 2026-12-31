# SNotice 进程架构

同一份 snotice 可执行文件承担两个角色。父进程常驻，只有用户打开设置或日志时才启动子进程。

## 平台边界

- Cargo 工作区包含桌面应用 `snotice` 和独立库 `snotice-core`。核心不依赖 GPUI、原生编译脚本或系统事件循环，不允许 unsafe 代码。运行 `cargo test --locked -p snotice-core` 可单独验证。
- `core/src/hooks.rs` 负责模板、规则校验和效果参数生成；`core/src/notification.rs` 处理通知默认值和参数规范化。快捷键文本解析不涉及 Carbon 键码。
- `core/src/storage.rs` 优先读取 SNOTICE_CONFIG，否则使用系统配置目录下的 net.zouri.snotice/config.json。写入使用同目录临时文件原子替换。
- `src/platform` 是桌面端原生调用入口。目前仅提供 macOS 实现；Swift 和 Objective-C 的 Rust FFI、回调和指针所有权集中在 `src/platform/macos`。托盘和窗口操作仍由主线程驱动。

## 父进程

- src/main.rs 初始化 GPUI 事件循环、菜单栏和服务，不创建常驻设置窗口。src/tray.m 将菜单动作发回 Rust。
- src/server.rs 在专用线程运行 Tokio 和 Axum，负责访问控制、REST 和 MCP。通知参数由核心校验，实际投递交给平台层。
- src/triggers.rs 在父进程按需启动独立的 Tokio 工作线程，管理 IPv4 组播和 MQTT 订阅，不随 HTTP 重启。配置通过 panel.rs 传回父进程；连接状态变化只刷新已经打开的面板。网络触发器和快捷键共用通知校验、通道开关和投递流程。
- src/hooks.rs 调用核心渲染规则并并发投递组合效果。HTTP 使用 POST /api/hooks/{id}；设备消息按服务 ID 和主题匹配。src/triggers/services.rs 管理多组播及多外部 MQTT 服务，同一服务共享连接，修改配置时只重建受影响的工作任务。
- src/hotkeys.rs 管理全局快捷键（type 3），由父进程的 src/tray.m 在主线程通过 Carbon 注册。按键事件使用空参数触发通知，不依赖 HTTP 或设置窗口。保存时先注册新组合，写入成功后才释放旧组合。
- src/triggers/local.rs 在父进程使用独立运行时承载内置 MQTT Broker，默认关闭，不持久化 MQTT 消息。开启局域网监听需要认证；关闭时销毁运行时和客户连接。服务配置及触发器模板不通过 MCP 公开。
- src/Overlay.swift 在主线程处理 AppKit 面板、Core Animation、显示器布局和系统通知。每个目标显示器独立建窗，动画结束或屏幕布局改变时清理。
- src/AnimationLibrary.swift 解析内置和自定义动画 ID。设置子进程在主线程选取 MOV，后台校验并复制到应用支持目录。自定义位置编辑器在后台抽取最多 48 帧缩略图，由 GPUI 在设置窗口内循环绘制，拖动与滑块共用同一组百分比坐标。配置只记录本地素材 ID 和播放参数；「单独预览」与正式触发均由父进程在透明面板中使用 AVPlayerLayer 静音播放，停止、替换或播放结束时释放。
- src/prefs.rs 管理运行时配置、原子写入的 JSON 和内存日志。登录项状态由系统维护。

## 窗口子进程

GPUI 在窗口子进程直接绘制完整界面。src/workspace.rs 管理导航和窗口状态，src/workspace/ 下的 Rust 模块实现通用控件、触发器编辑与效果预览、服务管理和提示音裁剪。文本输入和颜色选择使用 gpui-component，图标编译进二进制。src/SoundLibrary.swift 仅提供系统字体、音频文件与波形处理能力；文件选择和 AppKit 操作在主线程执行，波形解码在后台执行。通道开关和屏幕位置由通用设置管理，网络监听由服务设置管理，通知效果由触发器管理。预览及本机测试通过 panel.rs 交给父进程执行，异步获取投递结果，避免系统授权弹窗阻塞 IPC。

src/panel.rs 以内部参数 --panel-child 启动同一可执行文件，通过继承的 stdin/stdout 交换逐行 JSON，不额外监听端口。stdout 专用于协议，诊断写入 stderr。配置保存、日志刷新与清空、预览请求交给父进程处理。重复打开时切换已有窗口。子进程关窗退出，父进程等待并回收。管道断开时子进程退出。

## 构建边界

Cargo 管理 Rust 依赖。build.rs 使用 swiftc 和 clang 编译原生桥接代码，package.sh 组装应用、图标和 Info.plist，并进行本地签名。Bundle ID 为 net.zouri.snotice。当前没有其他操作系统的原生后端。
