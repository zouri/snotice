# SNotice 进程架构

同一份 snotice 可执行文件承担两个角色。父进程常驻，只有用户打开设置或日志时才启动子进程。

## 父进程

- src/main.rs 初始化 GPUI 事件循环、菜单栏和服务，不创建常驻设置窗口。src/tray.m 将菜单动作发回 Rust。
- src/server.rs 在专用线程运行 Tokio 和 Axum，负责访问控制、REST 和 MCP。src/notification.rs 校验请求、合并默认值并通过 C ABI 调用 Swift。
- src/Overlay.swift 在主线程处理 AppKit 面板、Core Animation、显示器布局和系统通知。每个目标显示器独立建窗，动画结束或屏幕布局改变时清理。
- src/prefs.rs 管理运行时配置、原子写入的 JSON 和内存日志。登录项状态由系统维护。

## 窗口子进程

src/panel.rs 以内部参数 --panel-child 启动同一可执行文件，通过继承的 stdin/stdout 交换逐行 JSON，不额外监听端口。stdout 专用于协议，诊断写入 stderr。配置保存、日志刷新与清空、预览请求交给父进程处理。src/settings.rs 提供设置与分页日志；重复打开时切换已有窗口。子进程关窗退出，父进程等待并回收。管道断开时子进程退出。

## 构建边界

Cargo 管理 Rust 依赖。build.rs 使用 swiftc 和 clang 编译原生桥接代码，package.sh 组装应用、图标和 Info.plist，并进行本地签名。Bundle ID 为 net.zouri.snotice。当前没有其他操作系统的原生后端。
