# 从源码构建 Windows 包

## 目录和依赖

此仓库只保存统一启动器、核心适配、菜单、版本清单和测试。构建缓存及安装文件都在忽略的 build/ 目录内。不要把游戏目录、原启动器目录或存档当作构建目录使用。

在 macOS 上使用 Node 24、pnpm、Python 3.11 或更高、Rust 1.98.1 的 x86_64-pc-windows-gnu 目标、LLVM-MinGW、Git、curl、tar、NSIS 3 和 7-Zip。LLVM_MINGW 指工具链根目录，MAKENSIS 与 SEVENZIP 指可执行文件。NSISDIR 可指向 NSIS 的 share/nsis。未指定时脚本会尝试本工作区的工具缓存。前端依赖版本由 pnpm-lock.yaml 锁定。

```sh
rustup target add x86_64-pc-windows-gnu --toolchain 1.98.1
export LLVM_MINGW=/path/to/llvm-mingw
export MAKENSIS=/path/to/makensis
export SEVENZIP=/path/to/7zz
sh scripts/release.sh
```

scripts/fetch.py 只在构建时获取固定版本的归档，下载后校验 SHA-256。可以预置 build/downloads 后执行 python3 -B scripts/fetch.py --check。网络不可用时，预先准备源仓库和包管理器缓存。VODKA_SOURCE、LARP_SOURCE、KOVAK_SOURCE、KEROSENE_SOURCE 可指向含指定提交的本地 Git 仓库。脚本只读取固定提交，不使用这些目录的未提交修改。

## 构建步骤

1. scripts/cores.py 在 build/ 下解出固定版本源树，安装适配代码，使用配套的预编译着色器；Darner 则直接校验官方预编译单文件 `darner.exe` 并附带 `SOURCE.txt` 与 `LICENSE` 写入 `build/payload/cores/darner`（同时 `scripts/source.py` 归档对应提交的源码以满足 GPL-3.0）。adapters/prepare 接入 prepare-shaders，adapters/replay.py 为三个核心增加 dayline-pipelines，沿用每个核心自己的队列和缓存写入器。adapters/warmup.py 对齐缓存标识，仅在目标历史为空时只读借用本机的绘制记录，写入仍由目标核心负责。adapters/drain.py 延长离线写入等待并报告失败。adapters/banner.py 统一游戏内进度和复用统计。adapters/hotkeys.py 统一 F9 面板、F10 手柄入口与 F11 冲突处理。adapters/saves.py 把 XGameSave 接到启动器传入的 UNIFIED_SAVES_DIR，运行中独占同级的 saves.lock。只有 VODKA、LARP、Kovak 三个自编译内置核心正常启动游戏才会收到该路径，Darner 使用独立存档与原生中文菜单。按 VODKA、LARP、Kovak 的顺序构建，后两者依赖第一份源树中的绘制函数和字库。源树可重新生成，修改请落到 adapters/ 和 scripts/ 中。
2. scripts/catalog.py 生成 catalog.json。每一行有稳定的设置 ID，映射到各自的配置文件、环境变量或启动参数。adapters/quick-menu.json 定义 F10 分组和候选项顺序。每次打开菜单，用核心的实时能力过滤只能在下次启动生效的设置。native.tsv 中的 $control 使用独立运行时接口，@ 表示直接改键，普通设置沿用核心的 When 判定。新增设置时同步更新映射测试和菜单用例。
3. scripts/plugins.py 只从已校验的压缩包提取需要的内容，scripts/chaos.sh 从固定的 Kerosene 提交编译随机事件扩展。scripts/dependencies.py 将相同的 FSR 和 XeSS 运行库放在 cores/common，其余按可执行文件的加载要求分别准备。NVIDIA 的本地组件与主包分开。
4. pnpm run build 生成前端。scripts/windows.sh 交叉编译启动器。scripts/stage.sh 把启动器、WebView2Loader 和说明放入 build/payload。
5. scripts/package.py 生成按用户安装的 NSIS 程序、免安装 ZIP、本地 NVIDIA ZIP 和 SHA256SUMS.txt。它将解包比对每个归档的文件名与内容。只在验证通过后替换 build/release 中的文件。

### VODKA 0.9 的界面适配

保留上游的帧时间采样、显存评估、绘制线程和 D3D12 合成。adapters/renderer/vodka-ui.patch 接入窗口显示、字体和管线通知。panel.rs 提供三核心共用的菜单布局与配色，dayline.rs 将绘制结果转换成预乘透明度的 RGBA。hud.rs 将新版采样数据映射到 F9，hud_rows.rs 提供共用行，Kovak 的采样接口由 kovak_panel.rs 对接。升级时可运行菜单测试检查缩放、窗口边界和半透明背景。

VODKA_BUILD_ID 包含启动器版本与核心提交号。构建会检查可执行文件中的标识，离线着色器和管线回放命令都使用本局的主机模式。

## 单独验证

```sh
pnpm test
pnpm run build
python3 -B -m unittest discover -s tests -p "test_*.py"
python3 -B adapters/menu/test_menu.py
(cd src-tauri && cargo +1.98.1 test --locked --offline -- --include-ignored)
python3 -B scripts/dependencies.py --check --local-dir build/local-runtimes
python3 -B scripts/package.py --verify
```

加 --include-ignored 会在临时用户目录中用实际包文件生成启动配置、切换修改器和检查可执行文件。没有准备 build/payload 时可略去此参数。菜单测试读取三个核心各自的 SETTINGS 定义，使用软件绘制和模拟的游戏回调。设置 VODKA_TEST_PICTURES 可将各滚动位置的画面输出到已建好的目录。软件测试不会启动游戏。

## 字体

adapters/menu/extra-glyphs.zlib 保存 F10 新增字形的压缩灰度遮罩。它们来自 Noto Sans SC，按 SIL OFL 1.1 使用，许可随源码和安装包提供。scripts/fonts.py 会合并上游字库并核对菜单字符。普通构建无需 Pillow 或原始字体。要扩展字库，可从 [Google Fonts 的指定提交](https://github.com/google/fonts/tree/a85815a42757630ce188fdad368c2dfc444d4773/ofl/notosanssc) 获取 NotoSansSC[wght].ttf，使用源树内的 bake_chinese.py 校验字体摘要并执行以下命令。之后重新构建三个核心。

```sh
uv run --no-project --with pillow==12.2.0 --with fonttools==4.64.0 python -B scripts/fonts.py --font build/downloads/NotoSansSC.ttf
```

## Windows 验收

在独立用户目录分别测试安装、免安装和卸载。逐个核心检查首次启动、进入游戏、F9 三种模式、手柄 View + Menu、F10 跨组连续滚动、实时调整、重启生效、改键和恢复默认。正常退出后重新打开启动器并核对当前方案。检查 AMD 与非 AMD 选择、手柄导航及按键提示。离线验证修改器互斥、车库状态保留、模组总开关和关闭后的启动。使用备份副本测试单份旧存档迁移、多份进度选择、重复导入保护和三核心交替读写。分别设置 KR 和 ViceMenu 的菜单键，检查切换后保持选择、恢复 F4 和 ViceHook 重载键冲突处理。签名、更新通道和公开发布不属于本地构建流程。


在同一台 Windows 电脑上，分别用空缓存和已有游玩记录执行「预编译全部内置核心」。检查 logs 中的 DAYLINE_NO_HISTORY、DAYLINE_SEED、DAYLINE_DRAINED 与 DAYLINE_CACHE_WARN，确认借用来源未变化。保持驱动与方案一致，在同一存档连续启动两次，比较第二次新建、加载和跳过的数量。切换修改器再复测。新场景的额外编译属于正常情况。

## 键鼠提示

adapters/prompts.py 在构建时从固定的 LARP 提交读取提示绘制函数和测试，复用到 Kovak，并为三个源码核心补全小键盘与标点标签（VODKA 0.9.2+ 使用自带的矢量按键提示模块）。三个核心继续用各自的输入映射、驾驶逻辑及手柄样式。LARP 的源码在构建时可用，上游控件编号、绘制函数或测试入口变化时，构建会中止。scripts/release.sh 分别运行三个核心的 prompts 测试，覆盖鼠标五键、方向箭头、组合提示和键盘标签。F10 的独立绘制代码位于 adapters/menu/mouse.rs。

## 跟进上游

在根目录执行 `sh scripts/refresh.sh`。脚本用 Python 3.11+ 和 Git 核对六个公开发行源（含 Darner），生成 build/upstream.json 和 build/update.patch 并检查能否应用。检查不会改变当前固定版本。通常只读取元数据。若 ViceHook 新版本附带的同版 Garage 压缩包摘要变化，则临时下载前后两个官方压缩包，分别验证摘要，并逐个比对路径与文件内容。只有安全路径与全部内容一致的重打包才可自动通过。遇到 GitHub 匿名请求限额时可用 `DAYLINE_GITHUB_TOKEN="$(gh auth token)" sh scripts/refresh.sh`。令牌仅用于 GitHub API 的直接请求。

- VODKA 使用 git.gtahub.st/github/git.vodka.build--skuza--vodka 的标签提交和同版本 Windows 资源包，使用发布页 SHA256SUMS.txt 核对摘要。adapters/renderer/vodka-ui.patch 保留中文绘制与交互适配。LarpCity 核对三套 FULL 包的源码提交、着色器清单和两种堆大小的配套文件。Kovak、Darner、Kerosene、ViceHook 和随附 Garage 分别核对发布文件与摘要。新版 ViceHook 沿用同一 Garage 版本时，校验两份压缩包后，仅允许已有 README.md、CHANGELOG.md 的文字修订及内容不变的重新打包。
- 相同版本摘要变化、发布物不全、网络故障及接口变化会明确报告。本地可以检查其他来源的候选补丁。自动发布要求五个来源都核验通过。只信任本地检查生成的报告。scripts/sync_sources.py 的 --trusted 只用于补入独立核对过的缺失摘要。
- .github/workflows/upstream.yml 收到服务器信号后在临时机器检查版本。有可用补丁时，独立作业应用补丁、编译、重建设置清单、测试菜单和模组、校验安装包。候选构建没有发布权限。Windows 独立验证安装、覆盖、卸载、用户文件保留、ZIP 一致性，以及三个核心的预编译命令与空缓存处理。全部成功后自动推送版本、标签与公开 GitHub Release，再同步至腾讯云。游戏画面、手柄和真实存档仍需要单独实机检查。

## 服务器定时器

腾讯云运行 dayline-watch.timer，每小时第 2、12、22、32、42、52 分钟检查公开元数据。发行版或附件变化时立即派发，另在每天 UTC 零点后首次成功轮询时复核一次。检查状态在 /var/lib/dayline-watch/last.json。派发失败不记录成功，下个周期会重试。单一来源失败不会清空其上次记录。如果缺失数据时已有变更触发检查，所有来源恢复后会再派发一次。

服务器只运行经审核的 deploy/watch.py 和 scripts/release_feed.py。使用 systemd-creds 加密的 Dayline 专用可写部署密钥，路径 /etc/credstore.encrypted/dayline-git，凭据名 dayline-git。SSH 使用 443 端口并验证 deploy/known_hosts。脚本仅获取提交对象，向 automation/upstream 追加一个文件树与 main 一致的触发提交，不执行仓库里的构建代码。密钥具有仓库写权限，应限制服务器管理权限，停用时可在仓库撤销该密钥。

更新部署时将 deploy/ 和 scripts/release_feed.py 复制到服务器的临时目录，审核后在该目录运行 `sudo sh deploy/install.sh`。用 `systemctl list-timers dayline-watch.timer` 查看下次时间，用 `journalctl -u dayline-watch.service` 查看上次运行。停用时运行 `sudo systemctl disable --now dayline-watch.timer` 并停止正在运行的 dayline-watch.service。不要删除历史下载目录。

## 腾讯云发布与自动更新

- 定时器的 automation/upstream 分支只触发 pulse.yml。upstream.yml 从默认分支检出代码和固定版本，忽略信号分支的源码与附件。手动运行时，sync 检查更新，release 在没有上游变化时也将当前版本的修订号加一，mirror 只核对并补发当前正式版。
- check 生成可应用的版本补丁。candidate 和 windows 都只有读取权限。promote 在新的机器上应用 check 输出的补丁，只接收候选包和生成的设置清单，生成源码包、校验文件及草稿。在分支和标签原子推送成功后将草稿转为正式版。主分支已经变化时停止，防止旧任务覆盖新版本。
- 签名任务单独使用 GitHub 的 tencent-release 环境，仅 main 可部署。DAYLINE_SIGNING_KEY 保存 Ed25519 私钥，DAYLINE_SSH_KEY 是仅限接收命令的 SSH 私钥，DAYLINE_HOST 是主机，DAYLINE_KNOWN_HOSTS 固定 dayline-origin 的 SSH 主机公钥。密钥不能写进 Git 或构建产物。仓库中的 deploy/index.pub 必须与客户端内置公钥一致。
- 在腾讯云的 HTTPS 站点上，用 root 运行 `sh deploy/install-publisher.sh /绝对路径/上传公钥 /绝对路径/站点配置文件`。服务器通过签名清单接收四份文件，保留最近 10 个版本，完成长度和 SHA-256 校验后原子替换 index.json。更新服务器可从上一版复用两个 ZIP 中的相同数据块，重建后按完整文件摘要再次验证。玩家端仍下载完整的签名安装包或免安装包。遇到中断时重跑 mirror，手动运行会对当前版本再做一次完整核对。不要覆盖同版已签文件。如需修复已发布的版本，使用 release 发布新的修订号。
- 0.1.9 起，WinHTTP 从原站 https://codex-reset.opentunnel.asia/dayline-updates/ 获取签名清单，失败时读取 COS 清单。下载优先使用 COS，原站提供备用下载及旧客户端升级。两个固定域名都禁用跳转。首次从 0.1.0 升级要手动安装。0.1.1 及以后可在启动器左下角管理自动更新和回滚。升级失败后的更新助手会保留必要的恢复信息。
- 公开的 Dayline-Source.zip 中 dayline/ 为该版程序源码和构建脚本，upstreams/ 中保存三个自行编译核心的固定源码与 Chaos 插件构建输入。独立源码包没有包含服务器凭据或运维工作流。

### COS 自动同步

上海桶 `main-1300270325` 的 `dayline-updates/` 目录提供安装包、便携包、源码、SHA-256 校验文件与签名清单。保留原站文件，旧版 WinHTTP 客户端不接受重定向。0.1.9 之前的版本可以照常从原站升级。签名私钥仍在原来的发布环境里，COS 同步服务只持有验签公钥和该目录的对象写入凭据。

在原站安装兼容 `request_checksum_calculation` 的系统版 boto3，使用 `systemd-creds encrypt --name=dayline-cos - /etc/credstore.encrypted/dayline-cos` 从标准输入加密一份含 `secretId`、`secretKey` 的 JSON。不要把值写进命令行、仓库或日志。子账号仅需管理该前缀下的发布对象，允许 PutObject 和该对象的公开读 ACL。脚本不修改桶策略，也不删除旧对象。旧版本退出最近 10 版的清单后，COS 仍保留已上传的归档。

在已安装原站接收器的主机上以 root 运行 `sh deploy/install-cos.sh`。更新 `/srv/dayline-updates/index.json` 会触发 `dayline-cos.path`，失败后每 5 分钟重试，开机和每天复核一次。同步只接受签名清单内的版本和文件，优先上传新版。首次上传会通过匿名 HTTPS 回读完整文件并校验 SHA-256，确认原站清单未变化后才写入相同的 COS 清单。手动复核可用 `systemctl start dayline-cos.service` 和 `journalctl -u dayline-cos.service`。如需停止同步，可停用 path 和 timer 并停止 service，原站仍可提供更新。

COS 不可用时，可在下述在线验收中另设 origin_only=true，核对腾讯云源站的签名清单、分段下载和升级结果。此模式不验证 COS。

Windows 在线验收在同步完成后运行 `check-draft.yml`，传入 `live=true` 和上一版本的标签。验收对比两站签名清单，检查 COS 分段返回的范围和内容，再用旧版更新助手校验候选包、应用更新并确认重启和存档保留。

### Windows 交叉链接预检

新装 LLVM-MinGW 后运行 `python3 -B scripts/mingw.py --check`，完整构建会自动执行。脚本向 x64 编译器查询 compiler-rt 内置库，配合工具链中的静态 libunwind，在 `build/mingw-runtime/` 生成 Rust Windows GNU 目标所需的 libgcc.a 和 libgcc_eh.a 别名。三个核心和启动器共用这一路径，原工具链保持只读。预检实际链接一个 Windows x64 程序，缺少目标或运行库时可在下载依赖和编译核心前发现。
