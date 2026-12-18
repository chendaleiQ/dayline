# Dayline 组件来源

本项目的启动器、统一菜单和适配代码使用 GPL-3.0-or-later。各上游组件按照各自许可条款使用。构建时不下载游戏本体。腾讯云同版目录下的 Dayline-Source.zip 提供启动器源码、适配补丁、三个重新编译核心的固定源码和 Chaos 构建输入。

## 核心

| 项目 | 构建依据 |
| --- | --- |
| [VODKA](https://github.com/skuza-oss/vodka/releases/tag/v0.7.7) | 6a4f304a73eb96a7ba3504a956ec93f4d6527614，源码与配套资源来自同一发行版 |
| [LarpCity](https://git.larpcity.xyz/larpcity/larp/releases/tag/v1.4-rc.2) | d659cb9a8f767c9dcc6a5c412fabce8f62fdfca8，核对三种 FULL 包。AMD 变体基于相同源树启用 AMD 编译开关，未复刻上游历史分支的每个提交 |
| [Kovak](https://github.com/Diegodevcpp/Kovak/releases/tag/v1.3.0) | 1a0ee995f6c6c422e924d8c2a3e40015ae6fa6c1 |
| [VIctory Bogdy](https://git.victorybogdy.com/victory-bogdy/victory-bogdy/releases/tag/v2.6.0) | 官方包的 victory-amd.exe，保留 build-info.json、NOTICE.md 与 LICENSE。发行版本的完整匹配源码尚未核实 |

中文界面补丁沿用 [原有移植](https://github.com/chendaleiQ/vodka/tree/126d8a15405d5e2e6d494ff5c95e31ff110cba0b) 中的绘制与输入适配，随本项目维护。前三个程序由 scripts/cores.py 从源码重新构建。修改涉及菜单、文字绘制、输入、插件目录和 Windows 交叉编译。原始来源和提交号同时写在相应核心目录下的 SOURCE.txt。上游项目、移植和研究贡献者见各项目自带的 LICENSE、NOTICE、CREDITS 和 licenses 目录。

## 插件

- [Kerosene 0.13.5-alpha](https://github.com/ACDevkit/Kerosene/releases/tag/v0.13.5-alpha) 的 larp 与 victory-darner 变体，附带各自版本的 ViceHook。
- [Kerosene 本地源码](https://github.com/chendaleiQ/Kerosene) 的 examples/chaos-addon，基于 2fb1ef09278750566e2e7bf2823b3fd85e072bb1 构建。声明见 licenses/chaos。
- [ViceHook 0.15.0](https://github.com/0x000NULL/vicehook/releases/tag/v0.15.0) 提供 ViceMenu、ViceHook.dll 和 Ethan Aldrich 的 Garage 1.2.0。声明见 licenses/vicehook。
- Bogdy Menu 和配套加载器来自上述 VIctory Bogdy 发行包。构建排除了随包的临时状态和恢复点。

## 库与字体

使用 Tauri 2、WebView2、D3D12 Agility SDK、VC++ 运行库、SDL3、AMD FSR、Intel XeSS 和相关依赖。字体声明见 licenses/NotoSansSC-OFL.txt 和 cores/vodka/licenses/Archivo-OFL.txt。各目录的上游说明可能涵盖原发行包中的其他组件，实际文件以本包清单为准。NVIDIA DLSS 与 Streamline 单独放在本地组件包中。本地组件包不随公开更新分发。
