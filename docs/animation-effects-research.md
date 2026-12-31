# SNotice 动画特效与素材选型

## 当前实现

动画特效的编号为 `5`，与提示音、弹幕等通道独立。以下是触发器配置片段，不是 HTTP 请求体：

```json
{
  "fx": [5],
  "cfg": {
    "animation": "builtin:speed",
    "animationPosition": "bottomCenter",
    "animationSize": 35
  }
}
```

- [核心规则](../core/src/hooks.rs) 校验素材 ID 和播放参数。HTTP、MQTT、组播和快捷键触发时读取本机配置，不从外部消息加载视频路径或 URL。
- [设置子进程](../src/workspace/effects.rs) 负责编辑和缩略图预览。单独预览通过 [IPC](../src/panel.rs) 交给父进程，和正式触发使用相同的播放实现。
- macOS 支持内置和自定义 MOV。[素材库](../src/platform/macos/AnimationLibrary.swift) 负责导入和解析，[原生面板](../src/platform/macos/Overlay.swift) 通过 AVPlayerLayer 静音播放。Windows 与 Linux X11 通过 [GPUI 播放器](../src/effects/movie.rs) 播放内置透明 WebP。Wayland 不支持浮窗。
- 同类替换，异类叠加。投递成功不代表播放完成，也不保证独立提示音与首帧严格同步。详见[进程架构](architecture.md)。

## 渲染方案

| 方案 | 适合的素材 | 对 SNotice 的取舍 |
| --- | --- | --- |
| Core Animation | 连击数字、附加粒子、简单图形运动 | [CAEmitterLayer](https://developer.apple.com/documentation/quartzcore/caemitterlayer) 控制粒子生成与消散；[CAKeyframeAnimation](https://developer.apple.com/documentation/quartzcore/cakeyframeanimation) 控制轨迹和节奏。适合辅助叠加，无需用代码逐个重画礼物。 |
| HEVC with Alpha | 已经渲染好的丝带翻卷、礼盒打开、金属反光 | [Apple 演示与制作说明](https://developer.apple.com/videos/play/wwdc2019/506/)确认 macOS Catalina 起可用 `AVPlayerLayer` 透明合成。运动和材质在导出时定稿，不适合临时改变内部结构。 |
| Lottie | 设计师用 After Effects 制作的矢量徽章、图标和线条动画 | [Airbnb 官方库](https://github.com/airbnb/lottie-ios)在 macOS 支持 Bodymovin JSON。适合已有成套矢量资产时接入；少数简单预设不值得为此改构建流程。 |
| PAG | 头像、姓名必须跟随模板内的变形、遮挡和转场 | [腾讯 libpag](https://github.com/Tencent/libpag/blob/main/README.zh_CN.md) 支持矢量与位图混合、运行时替换文字和图片。目前未接入。 |
| VAP | 直播礼物的透明动画播放 | [腾讯 VAP](https://github.com/Tencent/vap) 的开源方案列出 iOS、Android 和 Web，未列出原生 macOS 播放器。适合参考效果，不建议作为本项目首选；这也不能说明抖音采用了 VAP。 |

## 验证

- [AnimationMedia.swift](../tests/macos/AnimationMedia.swift) 检查自定义素材导入和四个内置 MOV 的透明像素。[ReducedOverlay.swift](../tests/macos/ReducedOverlay.swift) 检查减少动态效果时的布局和时长。
- 在真实桌面上检查黑白背景下的透明边缘、多屏位置、全屏应用、连续替换、手动停止和拔掉副屏。播放结束或替换后检查面板、播放器和观察者是否释放，旧回调不应关闭新面板。
