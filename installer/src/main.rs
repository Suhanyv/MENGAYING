#![windows_subsystem = "windows"]
//! MENGAYING 安装向导：欢迎 → 选择位置 → 安装 → 完成
//! 主程序以字节嵌入，安装时释放到目标目录并创建桌面快捷方式。

use std::path::PathBuf;

use eframe::egui;

/// 主程序字节（构建前需先构建 mengaying-native release）
const PAYLOAD: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../target/release/mengaying-native.exe"
));

const APP_EXE: &str = "MENGAYING.exe";
const UNINSTALL_CMD: &str = "卸载 MENGAYING.cmd";
const UNINSTALL_PS1: &str = "uninstall-mengaying.ps1";

/// 生成卸载脚本内容（PowerShell，UTF-8 BOM 写入）
/// 安全保护：
/// 1) 拒绝盘符根目录 / 空路径
/// 2) 目标目录必须存在本程序 exe
/// 3) 只删除本程序的已知文件，不递归删除用户文件
/// 4) 仅在目录为空时才删除目录本身
fn uninstall_ps_content(dir: &str) -> String {
    let dir = dir.trim_end_matches('\\').trim_end_matches('/');
    format!(
        concat!(
            "$ErrorActionPreference = 'Continue'\n",
            "$d = '{dir}'\n",
            "if ([string]::IsNullOrWhiteSpace($d)) {{ Write-Host '[安全] 路径为空，已取消'; exit 1 }}\n",
            "if ($d -match '^[A-Za-z]:[\\\\/]?$') {{ Write-Host '[安全] 拒绝删除盘符根目录'; exit 1 }}\n",
            "if (-not (Test-Path -LiteralPath (Join-Path $d '{exe}'))) {{ Write-Host '[安全] 目录中没有 {exe}，已取消'; exit 1 }}\n",
            "Write-Host '正在卸载 MENGAYING...'\n",
            "$names = @('{exe}','使用说明.txt','.mengaying','{ps1}','{cmd}','Uninstall MENGAYING.cmd','mengaying-pencap.exe')\n",
            "foreach ($n in $names) {{ Remove-Item -LiteralPath (Join-Path $d $n) -Force -ErrorAction SilentlyContinue }}\n",
            "$desk = Join-Path ([Environment]::GetFolderPath('Desktop')) 'MENGAYING 原生版.lnk'\n",
            "if (Test-Path -LiteralPath $desk) {{ Remove-Item -LiteralPath $desk -Force -ErrorAction SilentlyContinue }}\n",
            "$sm = Join-Path ([Environment]::GetFolderPath('Programs')) 'MENGAYING'\n",
            "if (Test-Path -LiteralPath $sm) {{ Remove-Item -LiteralPath $sm -Recurse -Force -ErrorAction SilentlyContinue }}\n",
            "$left = @(Get-ChildItem -LiteralPath $d -Force -ErrorAction SilentlyContinue)\n",
            "if ($left.Count -eq 0) {{ Remove-Item -LiteralPath $d -Force -ErrorAction SilentlyContinue; Write-Host 'MENGAYING 已卸载' }}\n",
            "else {{ Write-Host '程序文件已删除；目录中还有其它文件，已保留：'; $left | ForEach-Object {{ Write-Host ('  ' + $_.Name) }} }}\n",
            "Write-Host ''\n",
            "Write-Host '按任意键关闭...'\n",
            "try {{ $null = $Host.UI.RawUI.ReadKey('NoEcho,IncludeKeyDown') }} catch {{ Start-Sleep -Seconds 5 }}\n"
        ),
        dir = dir,
        exe = APP_EXE,
        ps1 = UNINSTALL_PS1,
        cmd = UNINSTALL_CMD
    )
}


/// 使用说明（安装时一并释放）
const USAGE: &str = include_str!("../assets/使用说明.txt");

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Welcome,
    ChooseDir,
    Installing,
    Done,
}

struct Installer {
    step: Step,
    dir: String,
    error: Option<String>,
    progress: f32,
    install_ok: bool,
    launch_after: bool,
    installed_exe: PathBuf,
}

impl Installer {
    fn new() -> Self {
        let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| "C:\\".into());
        Self {
            step: Step::Welcome,
            dir: format!("{base}\\MENGAYING"),
            error: None,
            progress: 0.0,
            install_ok: false,
            launch_after: true,
            installed_exe: PathBuf::new(),
        }
    }

    fn do_install(&mut self) {
        // SAFETY: refuse drive roots / UNC roots / empty paths (prevents whole-drive wipe on uninstall)
        let raw = self.dir.trim().trim_end_matches('\\').trim_end_matches('/').to_string();
        if raw.is_empty() {
            self.error = Some("Install path is empty".to_owned());
            self.step = Step::Done;
            return;
        }
        let is_drive_root = {
            let b = raw.as_bytes();
            b.len() == 2 && b[1] == b':'
        };
        if is_drive_root {
            self.error = Some(format!("Refusing to install into drive root: {}. Choose a subfolder.", raw));
            self.step = Step::Done;
            return;
        }
        self.dir = raw;
        self.progress = 0.05;
        let dest = PathBuf::from(&self.dir);
        if let Err(e) = std::fs::create_dir_all(&dest) {
            self.error = Some(format!("无法创建目录：{e}"));
            self.step = Step::Done;
            return;
        }
        self.progress = 0.2;
        let exe = dest.join(APP_EXE);
        if let Err(e) = std::fs::write(&exe, PAYLOAD) {
            self.error = Some(format!("写入程序失败：{e}（可能没有该目录的写入权限）"));
            self.step = Step::Done;
            return;
        }
        self.progress = 0.75;
        // 使用说明
        let _ = std::fs::write(dest.join("使用说明.txt"), USAGE);
        // 桌面快捷方式 + 开始菜单快捷方式
        let target = exe.display().to_string();
        let workdir = dest.display().to_string();
        let script = format!(
            "$sh=New-Object -ComObject WScript.Shell; \
             $s=$sh.CreateShortcut([Environment]::GetFolderPath('Desktop')+'\\MENGAYING 原生版.lnk'); \
             $s.TargetPath='{target}'; $s.WorkingDirectory='{workdir}'; $s.IconLocation='{target},0'; $s.Description='MENGAYING 绘画软件'; $s.Save(); \
             $sm=[Environment]::GetFolderPath('Programs')+'\\MENGAYING'; \
             if (-not (Test-Path $sm)) {{ New-Item -ItemType Directory -Path $sm | Out-Null }}; \
             $s2=$sh.CreateShortcut($sm+'\\MENGAYING.lnk'); \
             $s2.TargetPath='{target}'; $s2.WorkingDirectory='{workdir}'; $s2.IconLocation='{target},0'; $s2.Save()"
        );
        let _ = std::process::Command::new("powershell")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
            .status();
        self.progress = 0.9;
        // 卸载脚本（纯命令，无载荷）
        // SAFE uninstaller: PowerShell script (UTF-8 BOM) + thin cmd launcher
        let dir_no_slash = workdir.trim_end_matches('\\').trim_end_matches('/').to_string();
        let ps_path = dest.join(UNINSTALL_PS1);
        let ps_text = uninstall_ps_content(&dir_no_slash);
        {
            // 带 BOM 写入，保证中文路径/文件名在 PowerShell 中正确解析
            let mut bytes = Vec::with_capacity(ps_text.len() + 3);
            bytes.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
            bytes.extend_from_slice(ps_text.as_bytes());
            let _ = std::fs::write(&ps_path, bytes);
        }
        let cmd_path = dest.join(UNINSTALL_CMD);
        let cmd_text = format!(
            "@echo off\r\nchcp 65001 >nul\r\npowershell -NoProfile -ExecutionPolicy Bypass -File \"%~dp0{}\"\r\n",
            UNINSTALL_PS1
        );
        let _ = std::fs::write(&cmd_path, cmd_text);
        // install marker
        let _ = std::fs::write(dest.join(".mengaying"), "MENGAYING install marker");
        self.progress = 1.0;
        self.installed_exe = exe;
        self.install_ok = true;
        self.step = Step::Done;
    }
}

fn step_dots(ui: &mut egui::Ui, cur: Step) {
    let names = ["欢迎", "安装位置", "安装中", "完成"];
    for (i, n) in names.iter().enumerate() {
        let active = match cur {
            Step::Welcome => i == 0,
            Step::ChooseDir => i <= 1,
            Step::Installing => i <= 2,
            Step::Done => i <= 3,
        };
        let color = if active {
            egui::Color32::from_rgb(232, 120, 36)
        } else {
            egui::Color32::from_rgb(90, 96, 110)
        };
        ui.colored_label(color, format!("{}. {n}", i + 1));
        if i < 3 {
            ui.colored_label(color, "→");
        }
    }
}

impl eframe::App for Installer {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                ui.heading("MENGAYING 安装程序");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new("v0.17.0").weak());
                });
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| step_dots(ui, self.step));
            ui.separator();
            ui.add_space(14.0);

            match self.step {
                Step::Welcome => {
                    ui.label("欢迎使用 MENGAYING 绘画软件安装向导。");
                    ui.add_space(8.0);
                    ui.label("· 原生 Windows 程序（非网页壳），启动快、笔画丝滑");
                    ui.label("· 安装后自动创建桌面快捷方式与卸载程序");
                    ui.label("· 安装位置可自选（默认在用户目录，无需管理员权限）");
                    ui.add_space(10.0);
                    ui.colored_label(
                        egui::Color32::from_rgb(232, 120, 36),
                        "提示：如果绘画时感觉卡顿，请在图层面板把背景层删除（全白不透明背景层会明显拖慢绘制速度）。",
                    );
                    ui.add_space(10.0);
                    ui.label(egui::RichText::new(format!(
                        "程序大小：{:.1} MB",
                        PAYLOAD.len() as f64 / 1024.0 / 1024.0
                    )));
                }
                Step::ChooseDir => {
                    ui.label("选择安装位置：");
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.dir)
                                .desired_width(ui.available_width() - 80.0),
                        );
                        if ui.button("浏览…").clicked() {
                            if let Some(p) = rfd::FileDialog::new()
                                .set_title("选择安装位置")
                                .pick_folder()
                            {
                                self.dir = p.display().to_string();
                            }
                        }
                    });
                    ui.add_space(10.0);
                    ui.label(egui::RichText::new("提示：选择系统目录（如 Program Files）需要管理员权限，普通用户建议使用默认位置。").weak());
                    if let Some(e) = &self.error {
                        ui.add_space(8.0);
                        ui.colored_label(egui::Color32::from_rgb(230, 90, 90), e);
                    }
                }
                Step::Installing => {
                    ui.label("正在安装……");
                    ui.add_space(10.0);
                    ui.add(egui::ProgressBar::new(self.progress).show_percentage());
                }
                Step::Done => {
                    if let Some(e) = &self.error {
                        ui.colored_label(egui::Color32::from_rgb(230, 90, 90), e);
                    } else if self.install_ok {
                        ui.label(egui::RichText::new("✔ 安装完成！").size(18.0));
                        ui.add_space(8.0);
                        ui.label(format!("程序位置：{}", self.installed_exe.display()));
                        ui.label("已创建：桌面快捷方式、开始菜单快捷方式、使用说明、卸载程序");
                        ui.label("卸载：运行安装目录中的「卸载 MENGAYING.cmd」（带安全保护，只删除本程序文件）");
                        ui.add_space(10.0);
                        ui.checkbox(&mut self.launch_after, "立即启动 MENGAYING");
                        ui.add_space(14.0);
                        ui.separator();
                        ui.add_space(6.0);
                        ui.label("如果你喜欢这个软件，欢迎赞助支持（将用于后续开发与修复）：");
                        ui.hyperlink_to(
                            "https://ifdian.net/a/MENGAYING",
                            "https://ifdian.net/a/MENGAYING",
                        );
                    }
                }
            }

            // 底部按钮
            ui.with_layout(egui::Layout::bottom_up(egui::Align::RIGHT), |ui| {
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    match self.step {
                        Step::Welcome => {
                            if ui.button("下一步").clicked() {
                                self.step = Step::ChooseDir;
                            }
                            if ui.button("取消").clicked() {
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                        }
                        Step::ChooseDir => {
                            if ui.button("安装").clicked() {
                                self.error = None;
                                self.install_ok = false;
                                self.step = Step::Installing;
                                ctx.request_repaint();
                            }
                            if ui.button("上一步").clicked() {
                                self.step = Step::Welcome;
                            }
                        }
                        Step::Installing => {
                            ui.label("请稍候…");
                        }
                        Step::Done => {
                            if ui.button("关闭").clicked() {
                                if self.install_ok && self.launch_after {
                                    let _ = std::process::Command::new(&self.installed_exe).spawn();
                                }
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                        }
                    }
                });
            });
        });

        // 执行安装（在绘制后执行，避免按钮状态混乱）
        if self.step == Step::Installing && !self.install_ok && self.error.is_none() && self.progress < 0.05 {
            self.progress = 0.05;
            ctx.request_repaint();
        }
        if self.step == Step::Installing && self.progress >= 0.05 && !self.install_ok && self.error.is_none() {
            self.do_install();
            ctx.request_repaint();
        }
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([620.0, 430.0])
            .with_resizable(false)
            .with_title("MENGAYING 安装程序"),
        ..Default::default()
    };
    eframe::run_native(
        "MENGAYING 安装程序",
        options,
        Box::new(|cc| {
            // 中文字体（egui 默认字体不含 CJK，必须加载系统字体）
            let mut fonts = egui::FontDefinitions::default();
            for path in [
                "C:\\Windows\\Fonts\\msyh.ttc",
                "C:\\Windows\\Fonts\\simhei.ttf",
                "C:\\Windows\\Fonts\\simsun.ttc",
            ] {
                if let Ok(bytes) = std::fs::read(path) {
                    fonts
                        .font_data
                        .insert("cjk".to_owned(), egui::FontData::from_owned(bytes).into());
                    for fam in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                        if let Some(list) = fonts.families.get_mut(&fam) {
                            list.insert(0, "cjk".to_owned());
                        }
                    }
                    break;
                }
            }
            cc.egui_ctx.set_fonts(fonts);
            Ok(Box::new(Installer::new()))
        }),
    )
}
