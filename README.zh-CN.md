# Rovar

[English](README.md) | 简体中文

Rovar 是一款使用 Rust 和 [Solor](https://github.com/cradiy/solor) 构建的 UI 设计与原型工具。你可以在画布上绘制界面、复用组件、连接画板并测试交互。在桌面端，还可以让 AI 智能体直接编辑选中的图层。

Linux（Wayland）、macOS、Windows、桌面浏览器和 Android 平板均支持完整编辑。在 Android 手机上，可以整理项目、查看画板和播放原型。界面支持简体中文和英文。

![在 Rovar 原型编辑器中，将 Android 工作区的项目卡片连接到预览页](docs/screenshots/android-prototype.zh-CN.png)

<details>
<summary>查看更多用 Rovar 设计的 Android 界面</summary>

![Rovar 平板工作区设计稿，文件夹与项目预览显示在同一网格中](docs/screenshots/tablet-workspace.zh-CN.png)

![在 Rovar 中调整 Android 原型播放页的标题排版](docs/screenshots/android-player.zh-CN.png)

</details>

## 运行桌面端

安装稳定版 Rust、[just](https://github.com/casey/just) 和[对应平台的系统依赖](.github/actions/setup-rust/action.yml)，然后在仓库根目录安装与项目版本匹配的 Solor CLI 并启动编辑器。

```sh
just install-solor
just run
```

使用 Nix flakes 时，可以用 `nix run .#rovar` 启动编辑器，或用 `nix develop` 进入包含 Solor 和 just 的开发环境。支持 x86-64 和 ARM64 架构的 Linux，以及搭载 Apple 芯片的 Mac。

[旧版 GPUI 编辑器](crates/rovar-gpui) 仅保留源码供参考，后续不再维护。

## 功能

- **画布与布局** — 在多个页面中管理画板和图层。通过吸附、测距和对齐精确排版，用自动布局、网格和响应式约束适配不同尺寸。
- **矢量与媒体** — 绘制贝塞尔路径，用布尔运算组合形状，用蒙版裁剪内容。导入 SVG 时可保留矢量素材，也可将支持的图形转为可编辑路径。支持图片裁剪和音视频播放。
- **文字与外观** — 为选中的文字设置样式或高亮背景。叠加多层填充和描边，在画布上调整渐变色标，设置混合模式、阴影、发光、图层模糊和背景模糊。
- **组件与样式** — 跨文档复用组件和颜色样式。切换组件变体时，保留实例中对应的属性覆盖。
- **交互原型** — 一次点击或悬停可触发多个动作，包括打开浮层、切换变体、修改属性和控制媒体。支持嵌套滚动区域、固定图层和多种转场，可调节转场时长与缓动曲线。
- **工作区** — 用文件夹整理项目，按项目名或画板名搜索，从任意可见画板开始播放。可以在本地工作，也可以连接自托管服务器，在个人或团队工作区中同步文档和资源库。
- **导出** — 保存可继续编辑的 `.rovar` 副本，或将选区导出为 PNG 或 SVG。

## 试做一个交互原型

1. 选择 **新建设计**，绘制两个画板，在第一个画板中放一个按钮或图形。
2. 打开右侧的 **原型** 面板，将 **起始画板** 设为第一个画板。
3. 选中按钮或图形，依次选择 **点击时 → 添加动作 → 跳转到**，将目标设为第二个画板。
4. 选择 **转场**，点击 **播放**。点击刚才的按钮或图形测试跳转，按 **Esc** 返回编辑。

## 使用 AI 设计

在桌面端打开 **设置 → AI 设计**，安装或更新 [`rovar-design` 技能](skills/rovar-design/SKILL.md)。默认安装目录为 `~/.agents/skills`，也可以选择智能体使用的其他技能目录。

在 Rovar 中打开文档，使用支持技能和本地命令的 AI 智能体新建会话。选中画布上的一张卡片，试试这条指令。

> 使用 rovar-design，优化所选卡片的间距和文字层级，保留现有内容。

智能体可以读取选区、编辑图层、导入素材、配置交互并检查渲染预览。你可以直接在编辑器中撤销它的修改。自定义集成详见[本地编辑器协议](docs/agent-protocol.md)。

如需从源码安装技能，请先安装 [just](https://github.com/casey/just) 和 [Nushell](https://www.nushell.sh/)，再运行 `just install-skill` 或 `just install-skill-to /path/to/skills`。

## Web 与 Android

在仓库根目录运行 `just install-solor`，安装或更新与项目版本匹配的 Solor CLI。

### Web

Web 编辑器目前为实验性功能。请通过 HTTPS 或 localhost 访问，推荐使用支持 WebGPU 的浏览器。同一站点一次只能在一个浏览器标签页中打开 Rovar，但可以在编辑器内同时打开多个文档。

```sh
rustup target add wasm32-unknown-unknown
solor doctor web -p rovar --bin rovar --locked
```

如果缺少 `wasm-bindgen`，或版本与 `Cargo.lock` 不一致，请执行 `solor doctor` 提示的安装命令。

| 命令 | 用途 |
| --- | --- |
| `just serve` | 启动本地 Web 编辑器，访问终端输出的网址。文档保存在当前浏览器中。 |
| `solor run web -p rovar --bin rovar --locked --features web-server` | 单独预览服务器版 Web 登录页。实际登录需要运行 Rovar 服务器。 |
| `just build-web` | 将独立站点构建到 `dist/rovar-web/`，使用浏览器本地存储。 |
| `just build-server` | 构建内嵌 Web 编辑器的 Rovar 服务器。PostgreSQL、账号和部署配置详见[服务器说明](crates/rovar-server/README.zh-CN.md)。 |

使用本地 Web 版时，请在清除网站数据或更换浏览器前导出 `.rovar` 文档备份。

### Android

- **手机** — 从 **首页** 打开最近的项目，或选择 **从画板播放**。左右滑动切换画板，双指捏合缩放，点按 **播放** 试用原型。在 **工作区** 长按文件或文件夹可以重命名或移动。在 **设置** 中切换语言和主题。
- **平板** — 使用图层栏、属性栏和画布工具编辑设计稿、设置原型交互。长按图层或资源可以打开操作菜单。

安装 JDK、Android SDK 和 NDK。连接 ARM64 设备后，运行以下命令。

```sh
rustup target add aarch64-linux-android
solor doctor android -p rovar --bin rovar --locked --abi arm64-v8a
just run-android
```

连接多台设备时，在 `just run-android` 后加上 `adb devices` 列出的设备序列号。运行 `just build-android` 可在 `dist/rovar-android/` 中生成使用调试签名的 APK。使用 x86-64 模拟器时，先用 rustup 安装 `x86_64-linux-android` 编译目标，再运行 `just build-android x86_64`。

## 桌面端打包

运行 `just build` 在 `dist/` 生成当前平台的发行版目录。用 `just build all` 构建所有格式，也可以指定格式，例如在 Linux 上运行 `just build tar.gz,deb`。用 `solor doctor desktop -p rovar --bin rovar --locked --format all` 检查打包工具。

| 平台 | 命令 | 产物 |
| --- | --- | --- |
| Linux | `just build-linux` | 包含可执行文件、桌面启动项和图标的发行版目录 |
| Linux | `just build-linux-all` | AppImage、tar.gz、RPM、DEB 和 Arch 包 |
| [macOS](packaging/macos/README.md) | `just build-macos` | 适用于 Apple 芯片的应用、ZIP 和 DMG |
| [Windows](packaging/windows/README.md) | `just build-windows` | x64 安装包和免安装 ZIP |

## 参与贡献

欢迎提交 Issue 和 PR，反馈问题、提出设计建议，或贡献代码和文档。

[文件格式](crates/rovar-format/FORMAT.zh-CN.md) · [MIT 许可证](LICENSE)
