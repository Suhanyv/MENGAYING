# MENGAYING

一款轻量绘画软件。原生 Windows 应用（Rust + egui），自研位图引擎，启动快、大画布下笔画依然丝滑。

## 下载

**[⬇ 下载最新版本（安装包 / 便携版）](https://github.com/Suhanyv/MENGAYING/releases/latest)**

- `MENGAYING_Native_Setup_vX.X.X.exe` —— 安装向导（可选安装位置，自动创建桌面快捷方式）
- `MENGAYING_Native_Portable_vX.X.X.zip` —— 便携版，解压即用

## 特性

- **原生程序**：不含 WebView/浏览器壳，单文件 exe 约 5.7 MB
- **丝滑笔画**：持久笔迹会话 + 中点贝塞尔平滑，大画布实时合成（区域混合）
- **画笔/橡皮**：压力感应（Windows Ink / WinTab / HID 三通道就绪）、倾斜、5 种笔尖
- **图层系统**：13 种混合模式、透明度、蒙版、增删/复制/排序
- **编辑工具**：矩形选区、油漆桶、渐变（线性/径向）、形状、文字、吸管、移动
- **滤镜**：模糊、亮度/对比度、HSL
- **历史**：50 步撤销/重做，差分压缩（XOR-diff），内存占用可控
- **视图**：缩放、平移、画布旋转（左转/右转/回正）
- **界面**：5 套主题、左右面板可调宽可隐藏，中文字体自动加载
- **自动保存**：每 90 秒，启动时可恢复

## 构建

需要 Rust 工具链（stable）与 Windows 系统。

```bash
# 主程序（原生版）
cargo build -p mengaying-native --release
# 产物：target/release/mengaying-native.exe

# 安装向导（可选；需先构建主程序）
cargo build -p mengaying-setup --release
# 产物：target/release/mengaying-setup.exe
```

引擎冒烟测试：

```bash
node scripts/smoke-test.mjs
```

## 项目结构

```
engine/     位图引擎（Raster/Raster 池、图层合成、画笔、滤镜、选择、历史、编解码）
native/     原生桌面程序（eframe/egui 界面、笔输入、主题、文字渲染）
installer/  安装向导（Rust + egui，内嵌主程序）
src-tauri/  早期 WebView2 版本（保留存档）
scripts/    构建与测试脚本
```

## 使用说明

- 桌面文件 `使用说明.txt` 含快捷键表
- **性能提示**：如遇卡顿，请在图层面板删除「背景」层（全白不透明背景层会明显拖慢绘制）
- **数位板**：使用 Windows Ink 标准通道，Wacom 等主流品牌开箱即用；部分国产驱动（如 UGEE）仅向自家 SDK 程序发送笔数据，此时笔按鼠标模式工作、无压感

## 数据位置

文档自动保存：`%LOCALAPPDATA%\MENGAYING\autosave.mya`（如存在 F:\MENGAYINGData 则优先使用）

## 许可

MIT License，详见 [LICENSE](LICENSE)。

---

## 支持这个项目

如果你喜欢 MENGAYING，欢迎赞助支持。赞助的款项将全部用于后续的开发与问题修复。同时有任何问题和bug都可以发往邮箱

**赞助链接：** <https://ifdian.net/a/MENGAYING>

**邮箱：**<3619996982@qq.com>

感谢每一位支持者 ❤️
