# SNotice

macOS 菜单栏通知服务。Rust 常驻进程接收 HTTP 和 MCP 请求，调用系统通知或原生覆盖层。设置与日志共用按需启动的 GPUI 子进程，关窗后退出。

当前基线仅支持 macOS。没有旧版配置导入、Agent Hooks 或审批接口。

## 构建与启动

需要支持 Rust 2024 的工具链、Xcode 和 macOS SDK。在仓库根目录执行：

```sh
sh package.sh
open dist/SNotice.app
```

产物为本地临时签名的 `dist/SNotice.app` 和 `dist/SNotice.zip`，未经公证。首次使用系统通知需授权。登录启动使用 macOS 13+ 的 SMAppService，建议先将应用移到“应用程序”，再从设置启用。

## 接口

默认监听 `127.0.0.1:8642`。端口被占用时启动失败，请先退出占用端口的实例。

```sh
curl http://127.0.0.1:8642/api/status
curl http://127.0.0.1:8642/api/notify -H 'Content-Type: application/json' \
  -d '{"title":"构建完成","message":"可供下载"}'
curl http://127.0.0.1:8642/api/notify -H 'Content-Type: application/json' \
  -d '{"title":"完成","category":"flash_edge","edgeStyle":"dual","display":"all"}'
```

覆盖层类别为 `flash_full`、`flash_edge`、`barrage`。边缘效果可选 sweep、pulse、dual、dash、corner、rainbow。显示位置可选 primary、cursor、all。新动画替换当前动画。

`POST /api/mcp` 接收单次 JSON-RPC 请求，支持 initialize、ping、notifications/initialized、tools/list 和 tools/call。工具定义见 [tools.json](src/tools.json)，不提供 SSE 会话。

## 配置

设置保存到 `~/Library/Application Support/net.zouri.snotice/config.json`。界面可调整通知通道、特效、显示位置和预览时间。日志只保留最近 1000 条请求摘要，不落盘。

退出应用后可在 JSON 中设置 `bind` 和 `allow`，例如：

```json
{"bind":"127.0.0.1:8642","allow":"127.0.0.1,::1"}
```

可用 SNOTICE_CONFIG 指定独立配置文件。SNOTICE_BIND、SNOTICE_ALLOW、SNOTICE_SOUND、SNOTICE_FLASH、SNOTICE_BARRAGE 仅覆盖当次运行。白名单为逗号分隔的 IP 或 CIDR，按 TCP 对端校验。服务没有 TLS 或令牌认证，不要直接暴露公网。

[架构说明](docs/architecture.md)
