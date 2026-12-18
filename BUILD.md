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

1. scripts/cores.py 在 build/ 下解出固定版本源树，安装适配代码，使用配套的预编译着色器。按 VODKA、LARP、Kovak 的顺序构建，后两者依赖第一份源树中的绘制函数和字库。源树可重新生成，修改请落到 adapters/ 和 scripts/ 中。
2. scripts/catalog.py 生成 catalog.json。每一行有稳定的设置 ID，映射到各自的配置文件、环境变量或启动参数。adapters/quick-menu.json 单独定义 F10 中显示的分组与顺序。新增设置时同步更新映射测试和菜单用例。
3. scripts/plugins.py 只从已校验的压缩包提取需要的内容，scripts/chaos.sh 从固定的 Kerosene 提交编译随机事件扩展。scripts/dependencies.py 准备运行库。NVIDIA 的本地组件与主包分开。
4. pnpm run build 生成前端。scripts/windows.sh 交叉编译启动器。scripts/stage.sh 把启动器、WebView2Loader 和说明放入 build/payload。
5. scripts/package.py 生成按用户安装的 NSIS 程序、免安装 ZIP、本地 NVIDIA ZIP 和 SHA256SUMS.txt。它将解包比对每个归档的文件名与内容。只在验证通过后替换 build/release 中的文件。

## 单独验证

```sh
pnpm test
pnpm run build
python3 -B adapters/menu/test_menu.py
(cd src-tauri && cargo +1.98.1 test --locked --offline -- --include-ignored)
python3 -B scripts/dependencies.py --check --local-dir build/local-runtimes
python3 -B scripts/package.py --verify
```

加 --include-ignored 会在临时用户目录中用实际包文件生成启动配置、切换修改器和检查可执行文件。没有准备 build/payload 时可略去此参数。菜单测试用软件绘制和模拟的游戏回调，设置 VODKA_TEST_PICTURES 可将每页画面输出到已建好的目录。软件测试不会启动游戏。

## 字体

adapters/menu/extra-glyphs.zlib 保存 F10 新增字形的压缩灰度遮罩。它们来自 Noto Sans SC，按 SIL OFL 1.1 使用，许可随源码和安装包提供。scripts/fonts.py 会合并上游字库并核对菜单字符。普通构建无需 Pillow 或原始字体。要扩展字库，可从 [Google Fonts 的指定提交](https://github.com/google/fonts/tree/a85815a42757630ce188fdad368c2dfc444d4773/ofl/notosanssc) 获取 NotoSansSC[wght].ttf，使用源树内的 bake_chinese.py 校验字体摘要并执行以下命令。之后重新构建三个核心。

```sh
uv run --no-project --with pillow==12.2.0 --with fonttools==4.64.0 python -B scripts/fonts.py --font build/downloads/NotoSansSC.ttf
```

## Windows 验收

在独立用户目录分别测试安装、免安装和卸载。逐个核心检查首次启动、进入游戏、F10 切页、实时调整、重启生效、改键和恢复默认。正常退出后重新打开启动器并核对当前方案。检查 AMD 与非 AMD 选择、手柄导航及按键提示。离线验证修改器互斥、车库状态保留、模组总开关和关闭后的启动。使用备份副本测试存档导入与重复导入保护。签名、更新通道和公开发布不属于本地构建流程。
