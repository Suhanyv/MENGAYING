# MENGAYING 🎨

一个全新的类画图软件（Windows 桌面应用）。

- **架构**：Tauri 2 桌面壳 + Rust 核心引擎（编译为 WASM）+ TypeScript/WebGL2 画布前端
- **引擎**（`engine/`，纯 Rust）：文档模型、多图层、画笔、选区、滤镜、历史、PNG/JPG 编解码、工程文件
- **前端**（`src/`，TypeScript）：PS 风格深色界面、WebGL2 合成显示、工具与面板、中英双语 i18n、API 扩展框架
- **桌面壳**（`src-tauri/`，Rust）：文件对话框、文件读写、外部 API 代理、设置存储

## 环境要求（全部位于 F 盘）

| 组件                    | 位置                       |
| --------------------- | ------------------------ |
| Rust 工具链 (rustup)     | `F:\rustup` / `F:\cargo` |
| Node.js               | `F:\node`                |
| pnpm                  | `F:\node\pnpm.cmd`       |
| VS Build Tools (MSVC) | `F:\BuildTools`          |
| pnpm 存储               | `F:\pnpm-store`          |
| npm 缓存                | `F:\npm-cache`           |
| 应用数据                  | `F:\MENGAYINGData`       |

## 开发

```powershell
$env:PATH = "F:\node;F:\cargo\bin;" + $env:PATH
$env:RUSTUP_HOME = "F:\rustup"; $env:CARGO_HOME = "F:\cargo"
pnpm install
pnpm build:wasm      # 编译 Rust 引擎 → WASM
pnpm tauri dev       # 启动桌面应用（开发模式）
```

## 运行 / 构建

- **便携版（推荐）**：`F:\MEngAYiNg\target\release\mengaying.exe`，直接双击运行
- 完整安装包：`pnpm tauri build`，产物在 `src-tauri\target\release\bundle\`

## 文档

- 使用指南：[docs/USER\_GUIDE.md](docs/USER_GUIDE.md)
- 架构说明：[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)
- 路线图：[docs/ROADMAP.md](docs/ROADMAP.md)
