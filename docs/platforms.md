# 跨平台开发与迁移

## 桌面能力

以实际会话为准。Windows 和 Linux 仍处于实验阶段，表中列的是后端实现，不是实机验收结果。

| 功能 | macOS 13+ | Windows x64 | Linux X11 | 原生 Wayland |
| --- | --- | --- | --- | --- |
| 系统通知、提示音、登录启动 | 支持 | 支持 | 支持 | 支持 |
| 全局快捷键、闪屏、弹幕 | 支持 | 支持 | 支持 | 不支持 |
| 内置透明动画 | MOV | WebP | WebP | 不支持 |
| 自定义 MOV、定时移除系统通知 | 支持 | 不支持 | 不支持 | 不支持 |
| Codex 通知聚合 | 支持 | 支持 | 支持 | 支持 |
| Codex 来源应用前台免打扰、点击系统通知切回 Codex App | 支持 | 不支持 | 不支持 | 不支持 |
| OpenCode、DeepSeek Harness 点击返回来源终端 | 默认激活应用，精确定位另需开启并允许自动化 | 不支持 | 不支持 | 不支持 |
| 浮窗减少动态效果 | 系统设置 | 系统设置 | SNOTICE_REDUCE_MOTION=1 | 无浮窗 |

HTTP 和 MCP 状态中的 `overlays`、`notificationDuration`、`loginStartup` 表示支持浮窗、定时移除通知和管理登录启动，不表示已授权或已开启。`reducedMotionSource` 表示浮窗读取偏好的来源：`system`、`environment` 或 `none`，不是当前开关值。无图形会话时 `headless` 不声明任何桌面效果。

## 迁移已有配置

1. 退出两端应用，备份目标配置和素材。按 [README](../README.md) 中各平台的目录复制同版本的 `config.json`。检查监听地址、允许列表和 MQTT 服务是否适用于新机器。
2. 自定义音频需复制整个 `Sounds` 目录，含隐藏的 `.snotice.json`。系统提示音按文件名匹配，跨系统建议改选内置音。自定义 MOV 仅在 macOS 上可用，跨平台可改选内置动画；Wayland 需移除浮窗效果。
3. 在触发器列表查看已启用规则的警告，打开编辑器检查停用规则。缺少素材时重新导入同名文件或改选其他素材。不支持的效果保留在已选项中，可先添加支持的效果，再取消原项。关闭的通道不参与效果检查。
4. 登录启动由目标系统管理，不随配置迁移。确认应用位置后按需重新启用。快捷键使用目标平台键名显示，冲突时重新录入。

## 开发约定

- 在 `core/src/desktop.rs` 定义会话能力与规则兼容性；原生调用放入 `src/platform/<系统>/`。设置界面、HTTP 和 MCP 共用同一模型。不要在加载配置时按本机能力删除字段。
- 素材目录快照只用于提示。父进程在投递前重新解析素材；不支持的效果返回 501，缺少素材返回 422，均不部分投递。进程职责见[架构说明](architecture.md)。
- 工具链版本只在根目录 `rust-toolchain.toml` 更新。保留 `Cargo.lock`。打包入口见 [README](../README.md)，平台专属打包资源放在 `packaging/<系统>/`。macOS 的 Rust 和 Swift 共用 Cargo 设置的部署目标，调整最低版本时同步检查 `packaging/macos/Info.plist`。

在仓库根目录执行：

```sh
cargo fmt --all --check
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets --no-deps -- -D warnings
```

没有桌面依赖时可单独运行 `cargo test --locked -p snotice-core`。macOS 原生测试位于 `tests/macos/`；Linux 的 D-Bus 和 X11 测试需隔离会话，命令见 [CI](../.github/workflows/ci.yml)。测试不得启用登录项。

## 桌面运行验证

### Codex 通知回归

在已安装 Codex CLI 的 macOS 上运行 `python3 tests/codex_notification.py`。使用临时配置、真实的 `codex app-server` 和本地 Responses 测试服务，分别验证常驻进程正常和回环接收端不响应两种情况。每轮测试只收到一次原生权限请求，拒绝后标记文件不得创建。无响应时还会检查接收端确实收到了 Hook 请求，且 Codex 记录的 Hook 执行时间低于 1 秒。

### 原生桌面

先执行 `cargo build --locked -p snotice`。以下测试使用临时配置和回环端口，短暂打开设置窗口，验证常驻进程、单实例锁、HTTP/MCP、缺失素材、设置窗口刷新和 IPC 断开退出。

| 环境 | 命令 |
| --- | --- |
| macOS | `python3 tests/desktop_smoke.py target/debug/snotice macos --overlay` |
| Windows 交互桌面 | `python tests/desktop_smoke.py target/debug/snotice.exe windows --native --overlay` |
| Ubuntu（安装 CI 中的桌面测试依赖） | `xvfb-run -a sh tests/linux/desktop.sh` |

`--native` 会发送一条系统通知，`--overlay` 会播放内置动画。Windows 无 Explorer 的会话只跑单元测试、编译和快捷键冲突测试，不代表通过桌面验收。Linux 使用隔离的 D-Bus 托盘和通知接收器，检查注册次数和投递内容；X11 还检查窗口输入区域、动画像素变化、隐藏和重用。Weston 嵌套在 Xvfb 上提供输入设备，测试应用本身不继承 DISPLAY，须报告 Wayland 且拒绝浮窗。上述结果不覆盖真实桌面外壳的通知展示、多屏缩放或实体音频设备。
