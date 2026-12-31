# SNotice 发布流程

## 发布前

1. 确保要发布的提交包含 [CI 工作流](../.github/workflows/ci.yml)，仓库启用了 GitHub Actions，并允许发布任务使用内置的 `GITHUB_TOKEN` 写入仓库内容。无需配置个人令牌。建议用仓库规则保护 `v*` 标签的创建、修改和删除权限。
2. 在根目录 `Cargo.toml` 修改 `snotice` 的版本，运行 `cargo check -p snotice` 同步锁文件，检查并提交版本变更。只接受稳定版 `X.Y.Z`，不接受预发布或构建后缀。不要单独修改 Info.plist。
3. 先将提交推送到目标分支。可从 Actions 手动运行 SNotice，或在分支推送的最后一条提交消息中加入 `[package]`。下载 `verified-release` 检查产物；两种方式都不会发布。

## 推送标签

在仓库根目录使用 Python 3.11+ 读取当前版本，先确认工作区干净、HEAD 是目标提交且该版本尚未发布：

```sh
git status --short
git log -1 --oneline
version=$(python3 packaging/release.py) || exit 1
git tag -a "v$version" -m "SNotice v$version"
git push origin "refs/tags/v$version"
```

只推送本次标签，不要推送所有本地标签。GitHub Actions 检查标签和项目版本完全匹配，等待三端测试通过，再分别构建安装包。收集任务要求每个文件恰好出现一次，重新计算 SHA-256，核对文件名和平台生成的摘要。只有最后的发布任务有写权限；它在上传前复核清单和标签指向，自动生成发布说明，不覆盖已存在的 Release。

## 发布附件

| 平台 | 安装包与便携包 | 注意事项 |
| --- | --- | --- |
| macOS 13+ Apple Silicon | `SNotice-X.Y.Z-macos-arm64.dmg`、同名 ZIP | DMG 内拖至 Applications；仅本地签名，未经公证 |
| Windows x64 | `SNotice-X.Y.Z-windows-x64-setup.exe`、`SNotice-X.Y.Z-windows-x64.zip` | 安装到当前用户目录，提供开始菜单和卸载入口，未做发行者签名 |
| Ubuntu 24.04 amd64 | `snotice_X.Y.Z_amd64.deb` | 使用 `sudo apt install ./文件名.deb` 安装 |

每个附件配有 `.sha256`，另有五个安装包和便携包的汇总清单 `SHA256SUMS`。在下载目录运行 `shasum -a 256 -c 文件名.sha256`（macOS）、`sha256sum -c 文件名.sha256`（Linux），或用 PowerShell 的 `Get-FileHash 文件名 -Algorithm SHA256` 与摘要对照。摘要不替代发行者签名。

本地复现安装包：macOS 运行 `SNOTICE_INSTALLER=1 sh package.sh`；Windows 安装 Inno Setup 6.3+ 后在 PowerShell 设置 `$env:SNOTICE_INSTALLER='1'`，再运行 `./packaging/windows.ps1`。Linux 使用原有 `sh package.sh`。Windows 的静默安装、文件比对和卸载测试仅在 CI 临时环境执行，不修改登录项。

## 失败处理

- 临时网络或构建环境错误：在原标签触发的 Actions 运行中重跑失败任务。手动新建运行不发布。
- 版本不符、代码有误或标签已移动：核对提交，修复后使用新版本和新标签，不强推旧标签。
- 上传中断：先检查 Releases 中是否留下同版本草稿。确认未发布且确实是失败产物后，由维护者清理草稿，再重跑原任务。已公开的版本不要覆盖。
