# SNotice

macOS 菜单栏通知服务。Rust 常驻进程接收 HTTP、MCP、UDP 组播和 MQTT 消息，调用系统通知或原生覆盖层。设置与日志共用按需启动的 GPUI 子进程，关窗后退出。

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
# 将 ID 换成已创建的 HTTP 触发器编号，字段需与触发器定义一致
curl http://127.0.0.1:8642/api/hooks/ID -H 'Content-Type: application/json' \
  -d '{"project":"SNotice","version":"1.2.0"}'
```

覆盖层类别为 `flash_full`、`flash_edge`、`barrage`。边缘效果可选 sweep、pulse、dual、dash、corner、rainbow。显示位置可选 primary、cursor、all。同类动画相互替换，不同类别可同时显示。

`POST /api/mcp` 接收单次 JSON-RPC 请求，支持 initialize、ping、notifications/initialized、tools/list 和 tools/call。工具定义见 [tools.json](src/tools.json)，不提供 SSE 会话。

## 自定义触发器

从菜单栏打开「我的触发器」，点加号选择 HTTP、局域网组播、MQTT 或快捷键。系统通知、边缘闪光、全屏闪光、弹幕、提示音可多选。详情页的本机测试会实际投递通知，但不会向设备发送网络消息。

快捷键使用一个字母或数字，搭配 Control、Option、Command 中的至少一个，可加 Shift。例如 `⌥⌘N`。通知内容固定，不需要输入参数。关闭设置窗口后仍可在其他应用中触发，停用或删除该触发器会释放组合键。

网络触发器可定义文本、数字或布尔字段、示例值和可选默认值，用 `{字段名}` 组合通知内容。保存后在详情页复制地址和示例。

- HTTP 使用 `POST /api/hooks/{id}`。请求体是 JSON 对象，拒绝未知字段、类型不符和缺失必填值。暂停时返回 409。服务设置中的 HTTP 开关同时控制HTTP 触发器、状态查询和 MCP 监听。
- 「服务设置」可添加多个组播地址、多个外部 MQTT 服务器。同一服务的触发器共享连接；先解绑触发器再删除服务。每个数据报或发布消息对应一个 JSON 对象。每个输入每秒最多接收 8 条，超出丢弃。
- 内置 MQTT 默认关闭，仅本机监听。修改同端口的认证或监听范围前先关闭服务。局域网模式要求用户名和密码，传输未加密，仅在可信网络使用。内置服务密码保存在权限为 0600 的配置文件中，不要分享该文件。
- 请求日志记录来源、路径或主题、状态和耗时，不保存消息正文。菜单栏可暂停接收或静音。

## 网络服务

- 组播使用系统默认 IPv4 接口，各地址有独立的来源 IP/CIDR 白名单。组播没有身份认证，只在可信局域网启用，建议缩小到具体设备 IP。
- 外部 MQTT 支持主题通配符 `+`、`#`，订阅 QoS 1，跳过带 RETAIN 或 DUP 标记的消息，断开后每 5 秒重连。使用 `mqtts://主机:8883` 启用 TLS。
- 需要账号时，在启动常驻进程前设置 `SNOTICE_MQTT_USER`、`SNOTICE_MQTT_PASSWORD` 和 `SNOTICE_MQTT_BROKER`。最后一项必须和面板中的完整地址相同，防止切换服务器后误发凭据。密码不写入配置；建议只在 TLS 下使用账号。

## 配置

在「通用设置」管理闪屏、弹幕、声音开关、显示位置和菜单栏预览时长，在各触发器内配置通知效果。网络监听统一在「服务设置」管理。

升级时保留已有触发器和服务。原独立组播和 MQTT 配置不再生效，下次保存时移除。原 `POST /api/notify` 返回 404，请创建 HTTP 触发器并更新调用地址和请求字段。

设置保存到 `~/Library/Application Support/net.zouri.snotice/config.json`。界面可调整通知通道、特效、显示位置和预览时间。日志只保留最近 1000 条请求摘要，不落盘。

退出应用后可在 JSON 中设置 `bind` 和 `allow`，例如：

```json
{"bind":"127.0.0.1:8642","allow":"127.0.0.1,::1"}
```

可用 SNOTICE_CONFIG 指定独立配置文件。SNOTICE_BIND、SNOTICE_ALLOW、SNOTICE_SOUND、SNOTICE_FLASH、SNOTICE_BARRAGE 仅覆盖当次运行。白名单为逗号分隔的 IP 或 CIDR，按 TCP 对端校验。服务没有 TLS 或令牌认证，不要直接暴露公网。

[架构说明](docs/architecture.md)
