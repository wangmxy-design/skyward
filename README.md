# Skyward · 小米平板7（uke）

[English](README.en.md) | [上游项目 kirklin/skyward](https://github.com/kirklin/skyward) | [移植笔记](docs/uke.md) | [下载](../../releases)

这是 [kirklin/skyward](https://github.com/kirklin/skyward)（用 Rust 从零写的 recovery）的 fork，
在对它做**小米平板7**（`uke`，骁龙 7+ Gen 3 / SM7675）的适配与维护。

上游那份 codebase 本身就能认平板：布局在 `w > h && 宽 ≥ 840dp && 高 ≥ 520dp` 时自动切双栏，
uke 的 3200×2136 屏正好命中。这个 fork 补的是这台机器特有的几件事。

## 状态

| 功能 | 状态 | 说明 |
|---|---|---|
| 显示 | ✅ | 3200×2136，120Hz 扫描（144Hz 带宽不够，见下） |
| 触摸 | ✅ | Novatek NT36532，走小米自己的 touchfeature 服务解 THP 原始帧，270° 轴向映射；该服务与依赖库已打进镜像（`/skyward/touch`），不依赖 `/odm` 挂载 |
| 息屏 / 唤醒 | ✅ | 电源键正常；显示链路不关，只关背光 |
| WLAN | ✅ | QCA6750 / icnss2，可扫描并连接；MAC 用 persist 里的出厂值，与安卓一致 |
| 磁吸键盘 | ✅ | 加载 `nanosic_driver`（带出 `xiaomi_keyboard_driver`、`panel_event_notifier`），键盘可打字：终端、编辑器、输入框；US 键位，支持 Shift/Ctrl/Caps、退格/回车/Tab/Esc、方向键等；触控板光标暂未接，中文用屏上拼音键盘 |
| Skyward 更新 | ✅ | 更新检查指向本 fork 的 Release（`uke-YYYYMMDD`），支持直接下载 `.img`；可选 官方 / gh-proxy.org / gh-proxy.com 三条线路；镜像内 `release_tag` 与最新 Release 相同则显示「已是最新」 |
| 不依赖 Android | ✅ | 驱动模块（显示/触摸/键盘/充电/WLAN）、`wpa_supplicant`、WLAN 配置与触摸资源都打进镜像（`/skyward/modules`、`/skyward/libs`、`/skyward/wlan`、`/skyward/scripts`、`vendor/odm`），抹掉 Android 后仍可启动使用（可选版 `uke-20270102`） |
| 双系统 | ✅ | 槽位 B 的 macOS（UniXNU）或 Windows 会在双系统页列出，按根卷自动识别名称，可切槽位；切换只改活动槽位、不写 boot |
| 挂其他槽位分区 | ✅ | 挂载页多出 `esp`、`win` 两行：`esp`（FAT32）与 Windows 的 NTFS 可读写挂载（ntfs-3g，卷不干净时自动退只读并标注）；macOS（UniXNU）的 `win` 是 `SHNGROOT` 根卷，recovery 无法挂载并会明确提示 |
| 高级：AVB / 模块 | ✅ | 高级页新增「去除 AVB 校验」（按分区改 vbmeta flags，重启生效）和「模块管理」（读/启停 `/data/adb/modules` 的 Magisk/KernelSU 模块） |
| 充电限流 | ✅ | `[battery]` 写 `input_current`/`charge_current`（2A）；输入限流受充电口能力（SDP 500mA）钳制 |
| 分区 / 备份 / 安装 ROM | ✅ | 上游功能 |
| ADB / fastbootd / MTP | ✅ | 上游功能 |

## 刷入

镜像是基于 `OS4.0.4.0.XOZCNXM` 的 recovery 分区做的。厂商固件与触摸、WLAN 配置跨版本基本不变，
同型号设备一般无需改动。

```
fastboot flash recovery_a skyward-uke-20270102.img
fastboot reboot recovery
```

只写 `recovery_a`，不动 `boot` / `init_boot` / `vbmeta` / `super` / userdata —— 安卓启动和
装在槽位 B 的 Windows / macOS 都不受影响。回滚就把官方包里那份 `recovery.img` 刷回 `recovery_a`。

进 recovery：`adb reboot recovery`，或关机后 **电源 + 音量上**。

## 已知限制

- **144Hz 不能开**：线性（未压缩）帧缓冲在 144Hz 需要约 3.9GB/s，面板每帧欠载，只出顶部一条。
  已限制到面板首选的 120Hz。
- **槽位 B 进不了 recovery**：bootloader 在 B 槽只启 UEFI 载荷、不看 recovery 分区。从 Windows / macOS
  回来要用它自己的切槽工具，或 `fastboot set_active a`。
- 别用「安装第二系统」去装 Windows：那套会写 boot 分区，会和 Mu 双系统布局打架。
- **抹掉 Android 后**：启动、显示、触摸、WLAN、挂载 `esp` / NTFS 等仍正常（驱动与运行文件都在镜像内）；
  依赖 `/data` 或 `super` 的页面（解密、内部存储文件管理、备份恢复、安装 ROM、模块管理）没有内容。
- **macOS 的根卷在 recovery 里挂不了**：`win` 分区是 UniXNU 的 `SHNGROOT` 根卷（内部是 APFS），
  recovery 没有 APFS 驱动；`esp` 可以正常挂载。
- **磁吸键盘只支持按键**：终端/编辑器/输入框可以打字，但触控板移动光标还没接；键位是 US
  布局（中文用屏幕上的拼音键盘输入）。
- **在线更新指向本 fork**：只有从本仓库的 Release（tag `uke-YYYYMMDD`，附件 `skyward-uke-*.img`）
  下载才会被认出来；上游的 zip 包格式也仍兼容。

## 这台机器要了什么

见 [docs/uke.md](docs/uke.md)，逐项写了每个配置为什么这么设、怎么排查出来的：
显示带宽、面板低功耗模式、触摸服务与 ICU 库、WLAN 的四步启动（WPSS、固件路径、驱动配置、冷启动）、
以及双系统识别为什么要绕开上游的写入路径。

## 构建

需要 Rust 1.100 与 Android NDK；`skyward-pack` 依赖 unix 调用，要在 Linux 上跑。

```
cargo ndk -t arm64-v8a --platform 30 build --release -p skyward -p skyward-icu

skyward-pack recovery \
  --stock recovery.img \
  --binary target/aarch64-linux-android/release/skyward \
  --system-init target/system-init/aarch64-linux-android/release/system-init \
  --icu target/aarch64-linux-android/release/libicu.so \
  --config devices/uke.toml \
  --font MiSansVF.ttf --mono KirkMono-Regular.ttf --mono-license KirkMono-OFL.txt \
  --add libandroidicu.so:system/lib64/libandroidicu.so \
  --add libicui18n.so:system/lib64/libicui18n.so \
  --add libicuuc.so:system/lib64/libicuuc.so \
  --add libxml2.so:system/lib64/libxml2.so \
  --out skyward-uke.img
```

`--add` 的那四个库是小米触摸服务（`libxml2` → ICU）依赖的，recovery 自带的 ramdisk 没有，
本机也只存在 recovery 不挂载的 apex 里，所以从同一台机器的系统分区取；完整构建还会 `--add`
触摸服务与固件、`ntfs-3g` 三个文件，以及自包含所需的驱动模块、`wpa_supplicant` 与库、
WLAN 配置、`post_boot` 脚本和 `/odm` 触摸资源（见 `docs/uke.md` 与 Release 说明）。

发新 Release 时先把 `devices/uke.toml` 顶部的 `release_tag` 改成本次的 tag（如 `uke-20270102`）
再打包，镜像内的更新检查靠它判断「已是最新」。

## 与上游的关系

- 只维护 `uke` 分支，不向上游提 PR。
- `devices/uke.toml` 是设备配置；`docs/uke.md` 是移植笔记。
- 上游的英文说明保留在 [README.en.md](README.en.md)，上游的中文说明在 [README.zh-CN.md](README.zh-CN.md)。
- 同步上游：`git fetch origin main && git merge origin/main`。

## 许可

与上游一致（AGPL-3.0）。镜像里含从本机系统分区取的 ICU / libxml2 库与小米字体，分发时请留意各自的许可。
