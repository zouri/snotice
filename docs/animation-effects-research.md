# SNotice 如何接入直播礼物式特效

**建议增加一种「动画特效」通知效果，而不是为每个礼物写一套动画。** 先用 macOS 自带的 AVFoundation 播放带透明通道的短片，复用 SNotice 的透明窗口。主体、运动轨迹、烟雾、光影由素材提供，姓名、文案、连击数等可变内容由原生图层叠加。新增同格式素材不改播放器。

这里借鉴的是直播间的播放体验，不是接入直播平台。[抖音开放平台的礼物互动文档](https://developer.open-douyin.com/docs/resource/zh-CN/interaction/jierushuoming/hudongshuju/liwushuju)描述礼物事件及效果配置，不能由此推断客户端使用哪种动画格式。SNotice 继续使用[现有触发来源](architecture.md)。

## 从触发到播放

1. 在触发器的「通知效果」中勾选「动画特效」，选素材、位置、大小，点预览。可同时勾选弹幕和提示音。原有五种效果编号不变，新增 `5`。以下是**拟议的规则片段**，不是现有 HTTP 请求体：

   ```json
   {
     "fx": [4, 5],
     "cfg": {
       "tone": "system:Glass",
       "animation": { "asset": "builtin:celebrate", "anchor": "bottomCenter", "heightPct": 35 }
     }
   }
   ```

2. HTTP Hook、MQTT、组播或快捷键命中规则后，父进程按本机配置解析素材 ID。外部事件只传已声明的业务字段，不接收文件路径、视频数据或 URL。首版不增加接口，也不变更通用通知 API。
3. 在目标屏幕可用区域底部居中创建透明、鼠标穿透的局部面板。例中画布高度为可用高度的 35%，宽度按比例适配。短片只播一次，默认静音，结束即销毁。透明画布要包含完整运动和拖尾；若素材自带位移，不要再移动窗口。

## 项目改动点（建议）

| 位置 | 改动 |
| --- | --- |
| [工作区](../src/workspace.rs)、[编辑器](../src/workspace/editor.rs)、[效果控件](../src/workspace/effects.rs) | 扩展 `EFFECTS`、对应图标和面板，支持缩略图选择和单项预览。沿用 `play_sample` → [panel.rs](../src/panel.rs) → `hooks::sample`，不在设置进程建播放窗口。 |
| [hooks.rs](../src/hooks.rs) | 在 `validate` 和 `render` 中校验素材 ID、位置和尺寸。仿照提示音分支单独生成内部 `category: "animation"`，保留 `title/message/display`、设 `showSound: false`，不走只接受现有视觉类别的 [normalize](../src/notification.rs)。保存时校验结构，播放时处理素材被移除的情况。 |
| [配置](../src/prefs.rs)、[通用设置](../src/workspace/pages.rs)、[IPC](../src/panel.rs)、[默认值](../src/notification.rs) | 增加 `showAnimation` 通道开关及写入白名单，遵守通知总开关和现有显示器选择。老规则没有效果 5，不自动播放。 |
| [Overlay.swift](../src/platform/macos/Overlay.swift) | 扩展 `Notice`。在 `deliver` 显式分派新类别，否则会落到全屏闪光；在 `ScreenOverlay.show` 显式处理新类型，否则会进入弹幕分支。每屏持有播放器、图层和观察者，复用 `clear/reset/stop_effects`。 |
| [构建](../build.rs)、[打包](../package.sh) | 若新增 Swift 播放器文件，纳入 swiftc 输入和重编译跟踪；内置素材、缩略图及清单在签名前复制到 `Contents/Resources/Effects`，验证安装包和开发环境的资源查找。 |

## 素材与调度

- **先确定能拿到的素材。** 有透明母版时，首版统一成 HEVC with Alpha 的 MOV；建议先试 2 至 4 秒、30 fps 的局部画布。清单记录稳定 ID、名称、文件、缩略图和默认布局。普通不透明视频不会自动去背景。若现成素材只有 PAG 或 VAP，先拿一个真实文件验证能否从源工程重新导出，不能就按原格式评估播放器，不能仅改扩展名。
- **先内置，后导入。** 首版只验证两份不同宽高比的授权素材切换。需要用户素材库时，再参考[自定义提示音](../src/workspace/sounds.rs)，导入时验证文件、时长、像素尺寸及透明通道，复制到应用管理目录，分配本地 ID。不要把文件内容写进规则或 IPC。
- **首版沿用同类替换。** 不同效果可并发，单屏只播一份动画。高频使用再加合并：同一触发器、素材、目标屏幕和发送者短时重复时，只更新计数，不重启视频。若要求每份都播完，改为有上限、会过期的队列。现有 [send_all](../src/hooks.rs) 并发投递，不能保证独立提示音与视频首帧严格同步；需精确同步时由播放器统一起播并遵守声音开关。
- **投递与完成分开。** 资源不存在或校验失败应报错；播放器接受任务后即可回复，不让 HTTP 等整段视频。异步加载失败记日志并清理，不影响其他效果。停止、替换、切屏、播完和超时都走同一清理逻辑，解除观察、暂停并解绑播放器，用实例标识隔离旧回调。

## 渲染方案

| 方案 | 适合的素材 | 对 SNotice 的取舍 |
| --- | --- | --- |
| Core Animation | 连击数字、附加粒子、简单图形运动 | [CAEmitterLayer](https://developer.apple.com/documentation/quartzcore/caemitterlayer) 控制粒子生成与消散；[CAKeyframeAnimation](https://developer.apple.com/documentation/quartzcore/cakeyframeanimation) 控制轨迹和节奏。适合辅助叠加，无需用代码逐个重画礼物。 |
| HEVC with Alpha | 已经渲染好的丝带翻卷、礼盒打开、金属反光 | [Apple 演示与制作说明](https://developer.apple.com/videos/play/wwdc2019/506/)确认 macOS Catalina 起可用 `AVPlayerLayer` 透明合成。运动和材质在导出时定稿，不适合临时改变内部结构。 |
| Lottie | 设计师用 After Effects 制作的矢量徽章、图标和线条动画 | [Airbnb 官方库](https://github.com/airbnb/lottie-ios)在 macOS 支持 Bodymovin JSON。适合已有成套矢量资产时接入；少数简单预设不值得为此改构建流程。 |
| PAG | 头像、姓名必须跟随模板内的变形、遮挡和转场 | [腾讯 libpag](https://github.com/Tencent/libpag/blob/main/README.zh_CN.md) 支持矢量与位图混合、运行时替换文字和图片。当前主分支要求 macOS 12+，高于[本项目原生编译目标 11.0](../build.rs)，接入前需确认最低系统版本。 |
| VAP | 直播礼物的透明动画播放 | [腾讯 VAP](https://github.com/Tencent/vap) 的开源方案列出 iOS、Android 和 Web，未列出原生 macOS 播放器。适合参考效果，不建议作为本项目首选；这也不能说明抖音采用了 VAP。 |

## 验证计划

- **先验证素材，再做面板**：用实际样片在父进程主线程的透明 NSPanel 中验证首帧、透明边缘和释放，再接通一条触发器及预览。补测旧规则兼容、非法 ID、通道关闭、组合投递和预览停止。
- **位置与可访问性**：主体按每块屏幕的 [`visibleFrame`](https://developer.apple.com/documentation/appkit/nsscreen/visibleframe) 定位，避开 Dock、菜单栏和摄像头区域；横向装饰可以延展，主体保持比例。开启[减少动态效果](https://developer.apple.com/documentation/appkit/nsworkspace/accessibilitydisplayshouldreducemotion)时用静态图标淡入淡出替代大幅运动。
- **透明短片**：用透明背景的 ProRes 4444 母版转 HEVC with Alpha，按 [Apple 的建议](https://developer.apple.com/videos/play/wwdc2019/506/)优先用预乘 Alpha，检查 `containsAlphaChannel`，不能只看文件扩展名。待[首帧就绪](https://developer.apple.com/documentation/avfoundation/avplayerlayer/isreadyfordisplay)再显示。
- **实机验证**：先用黑白两种背景检查透明边缘，再测双屏、全屏、连续触发、手动停止和拔掉副屏。记录触发到首帧的时间、峰值内存、掉帧及结束后资源是否释放；尤其检查旧播放回调不会关闭新窗口。以上为技术选型，尚无实测性能数据。
