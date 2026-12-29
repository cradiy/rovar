# Rovar

[English](README.md) | 简体中文

Rovar 是一款使用 Rust 和 [Solor](https://github.com/cradiy/solor) 构建的 UI 设计与原型工具。你可以在画布上设计界面，连接画板制作交互原型，也可以将作品导出为 PNG 或 SVG。在桌面端，AI 智能体可以直接编辑画布上的图层，你也可以随时接手调整。

Rovar 支持 Linux（Wayland）、macOS、Windows 和 Web，提供简体中文和英文界面。你可以完全在本地工作，也可以连接自托管服务器，使用个人和团队工作区。

**桌面端和 Web 端默认使用 Solor。** [旧版 GPUI 编辑器](crates/rovar-gpui) 仅保留源码供参考，后续不再维护。

![Forma 数据面板](docs/screenshots/analytics.png)

<details>
<summary>查看更多用 Rovar 制作的设计</summary>

![Still 音乐播放器](docs/screenshots/music.png)

![Sora 界面组件](docs/screenshots/components.png)

</details>

## 运行桌面端

安装稳定版 Rust 和[对应平台的系统依赖](.github/actions/setup-rust/action.yml)，在仓库根目录运行以下命令。

```sh
cargo run --locked -p rovar
```

使用 Nix flakes 时，可以用 `nix run .#rovar` 启动编辑器，或用 `nix develop` 进入开发环境。支持 x86-64 和 ARM64 架构的 Linux，以及搭载 Apple 芯片的 Mac。

## 功能

- **画布与布局** — 在多个页面中管理画板和图层。通过吸附、测距和对齐精确排版，用自动布局、网格和响应式约束适配不同尺寸。
- **矢量与媒体** — 绘制贝塞尔路径，用布尔运算组合形状，用蒙版裁剪内容。导入 SVG 时可保留矢量素材，也可将支持的图形转为可编辑路径。支持图片裁剪和音视频播放。
- **文字与外观** — 为选中的文字设置样式或高亮背景。叠加多层填充和描边，在画布上调整渐变色标，设置混合模式、阴影、发光、图层模糊和背景模糊。
- **组件与样式** — 跨文档复用组件和颜色样式。切换组件变体时，保留实例中对应的属性覆盖。
- **交互原型** — 一次点击或悬停可触发多个动作，包括打开浮层、切换变体、修改属性和控制媒体。支持嵌套滚动区域、固定图层和多种转场，可调节转场时长与缓动曲线。
- **文件与同步** — 导出可编辑的 `.rovar` 文档，或将选区保存为 PNG 或 SVG。连接自托管服务器后，可同步文档和资源库，并在发生冲突时对比版本。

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

## Web

Web 编辑器目前为实验性功能。请通过 HTTPS 或 localhost 访问，推荐使用支持 WebGPU 的浏览器。同一站点一次只能在一个浏览器标签页中打开 Rovar，但可以在编辑器内同时打开多个文档。

构建 Web 版需要 [just](https://github.com/casey/just) 和 [Nushell](https://www.nushell.sh/)。在仓库根目录用 Nushell 运行以下命令，安装与 Rovar 匹配的 Solor CLI，并检查 Web 构建环境。

```nu
rustup target add wasm32-unknown-unknown
let solor = (open Cargo.toml).workspace.dependencies.solor
cargo install --locked --git $solor.git --rev $solor.rev cargo-solor --bin solor
solor doctor web -p rovar --locked
```

如果缺少 `wasm-bindgen`，或版本与 `Cargo.lock` 不一致，请执行 `solor doctor` 提示的安装命令。

| 命令 | 用途 |
| --- | --- |
| `just serve` | 启动本地 Web 编辑器，访问终端输出的网址。文档保存在当前浏览器中。 |
| `just build-web` | 将独立站点构建到 `dist/rovar-web/`，使用浏览器本地存储。 |
| `just build-server` | 构建内嵌 Web 编辑器的 Rovar 服务器。PostgreSQL、账号和部署配置详见[服务器说明](crates/rovar-server/README.zh-CN.md)。 |

使用本地 Web 版时，请在清除网站数据或更换浏览器前导出 `.rovar` 文档备份。

## 桌面端打包

安装 just 和 Nushell 后，运行 `just` 查看全部命令。安装包和压缩包默认输出到 `dist/`。

| 平台 | 命令 | 产物 |
| --- | --- | --- |
| Linux | `just build-linux` | Cargo 构建目录中的发行版可执行文件 |
| Linux | `just build-linux-all` | AppImage、tar.gz、RPM、DEB 和 Arch 包 |
| [macOS](packaging/macos/README.md) | `just build-macos` | 适用于 Apple 芯片的应用、ZIP 和 DMG |
| [Windows](packaging/windows/README.md) | `just build-windows` | x64 安装包和免安装 ZIP |

## 参与贡献

欢迎提交 Issue 和 PR，反馈问题、提出设计建议，或贡献代码和文档。

[文件格式](crates/rovar-format/FORMAT.zh-CN.md) · [MIT 许可证](LICENSE)
