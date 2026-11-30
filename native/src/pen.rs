//! 数位板笔输入：SetWindowSubclass 叠加窗口过程捕获 WM_POINTER（压力/倾斜）。
//! 不动原有窗口过程，与 winit/eframe 安全共存。

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::UI::Input::Pointer::{
    GetPointerInfo, GetPointerPenInfo, GetPointerType, POINTER_FLAG_INCONTACT, POINTER_INFO,
    POINTER_PEN_INFO,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    PT_PEN, WM_POINTERDOWN, WM_POINTERUPDATE, WM_POINTERUP,
};

#[derive(Clone, Copy, Default)]
pub struct PenSample {
    pub pressure: f32,
    pub tilt_x: f32,
    pub tilt_y: f32,
    pub in_contact: bool,
    pub last_ts: u64,
}

pub struct PenState {
    pub sample: PenSample,
    pub seen: bool,
}

static PEN: Mutex<PenState> = Mutex::new(PenState {
    sample: PenSample {
        pressure: 0.0,
        tilt_x: 0.0,
        tilt_y: 0.0,
        in_contact: false,
        last_ts: 0,
    },
    seen: false,
});
/// 已安装标记（0=未安装 1=已尝试）
static INSTALLED: AtomicUsize = AtomicUsize::new(0);
/// 诊断计数：收到的指针消息数 / 识别为笔的消息数
static PTR_MSGS: AtomicUsize = AtomicUsize::new(0);
static PEN_MSGS: AtomicUsize = AtomicUsize::new(0);
/// 各指针类型消息数（索引 = POINTER_INPUT_TYPE: 1..4）
static PTR_TYPES: Mutex<[usize; 5]> = Mutex::new([0; 5]);

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// 动态获取 dll 导出（windows-sys 0.59 移除的遗留 API）
fn dll_addr(dll: &str, name: &'static [u8]) -> usize {
    unsafe {
        let nd: Vec<u16> = dll.encode_utf16().chain(std::iter::once(0)).collect();
        let h = LoadLibraryW(nd.as_ptr());
        if h.is_null() {
            return 0;
        }
        let cname = name
            .iter()
            .copied()
            .chain(std::iter::once(0))
            .collect::<Vec<u8>>();
        GetProcAddress(h, cname.as_ptr()).map(|f| f as usize).unwrap_or(0)
    }
}

/// SUBCLASSPROC：额外两个参数（uIdSubclass, dwRefData）
unsafe extern "system" fn pen_subclass(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _id: usize,
    _ref: usize,
) -> LRESULT {
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // WinTab 数据包消息（国产驱动）
        if msg == crate::wintab::WT_PACKET {
            crate::wintab::handle_packet(l, w);
        }

        if matches!(msg, WM_POINTERDOWN | WM_POINTERUPDATE | WM_POINTERUP) {
            PTR_MSGS.fetch_add(1, Ordering::Relaxed);
            let pid = w as u32;
            if (1..0xFFFF).contains(&pid) {
                // 优先用 GetPointerInfo（消息自带 pointerType，GetPointerType 常因指针失效）
                let mut pinfo: POINTER_INFO = std::mem::zeroed();
                let mut t: windows_sys::Win32::UI::WindowsAndMessaging::POINTER_INPUT_TYPE = 0;
                if GetPointerInfo(pid, &mut pinfo) != 0 {
                    t = pinfo.pointerType as _;
                } else if GetPointerType(pid, &mut t) == 0 {
                    t = 0;
                }
                if let Ok(mut h) = PTR_TYPES.lock() {
                    if (t as usize) < h.len() {
                        h[t as usize] += 1;
                    }
                }
                if t == PT_PEN {
                    PEN_MSGS.fetch_add(1, Ordering::Relaxed);
                    let mut info: POINTER_PEN_INFO = std::mem::zeroed();
                    if GetPointerPenInfo(pid, &mut info) != 0 {
                        update(
                            info.pressure as f32 / 1024.0,
                            info.tiltX as f32,
                            info.tiltY as f32,
                            (info.pointerInfo.pointerFlags & POINTER_FLAG_INCONTACT) != 0,
                        );
                    }
                }
            }
        }
        // 转发给下一个子类/原窗口过程
        type D = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;
        let def: D = std::mem::transmute(dll_addr("comctl32.dll", b"DefSubclassProc"));
        if def as usize == 0 {
            return 0;
        }
        def(hwnd, msg, w, l)
    }));
    match r {
        Ok(lr) => lr,
        Err(p) => {
            let msg_str = if let Some(s) = p.downcast_ref::<&str>() {
                s.to_string()
            } else if let Some(s) = p.downcast_ref::<String>() {
                s.clone()
            } else {
                "未知 panic".to_owned()
            };
            let _ = std::fs::write(
                "F:\\temp\\native-panic.log",
                format!("subclass panic (msg={msg}): {msg_str}"),
            );
            0
        }
    }
}

/// 更新笔状态（WM_POINTER 与 WinTab 双通道共用，最后写入者生效）
pub fn update(pressure: f32, tilt_x: f32, tilt_y: f32, in_contact: bool) {
    if let Ok(mut st) = PEN.lock() {
        st.sample.pressure = pressure.clamp(0.0, 1.0);
        st.sample.tilt_x = tilt_x.clamp(-90.0, 90.0);
        st.sample.tilt_y = tilt_y.clamp(-90.0, 90.0);
        st.sample.in_contact = in_contact;
        st.sample.last_ts = now_ms();
        st.seen = true;
    }
}

/// 懒安装：找到主窗口后 SetWindowSubclass（每帧尝试直到成功）
/// 默认关闭（笔通道在当前数位板驱动下不可用，且窗口过程拦截有启动风险）；
/// 需要时设置环境变量 MENGAYING_PEN=1 开启。
pub fn install() {
    if std::env::var_os("MENGAYING_PEN").is_none() {
        return;
    }
    if INSTALLED.swap(1, Ordering::Relaxed) != 0 {
        return;
    }
    unsafe {
        let title: Vec<u16> = "MENGAYING"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        type F = unsafe extern "system" fn(*const u16, *const u16) -> HWND;
        let find: F = std::mem::transmute(dll_addr("user32.dll", b"FindWindowW"));
        if find as usize == 0 {
            return;
        }
        let hwnd = find(std::ptr::null(), title.as_ptr());
        if hwnd.is_null() {
            INSTALLED.store(0, Ordering::Relaxed); // 窗口还没创建，下帧再试
            return;
        }
        // SetWindowSubclass(hwnd, proc, uId, refData) -> BOOL
        type S = unsafe extern "system" fn(HWND, usize, usize, usize) -> i32;
        let set_sub: S = std::mem::transmute(dll_addr("comctl32.dll", b"SetWindowSubclass"));
        if set_sub as usize == 0 {
            return;
        }
        let proc_ptr = pen_subclass as *const () as usize;
        let ok = set_sub(hwnd, proc_ptr, 1, 0);
        if ok == 0 {
            INSTALLED.store(0, Ordering::Relaxed);
        } else {
            // 注意：不要调用 RegisterPointerInputTarget——它会把鼠标输入也转成
            // WM_POINTER（界面库不认），导致鼠标/笔在窗口内"停摆"。
            // 笔类 WM_POINTER 在 PMv2 感知窗口上会自动送达，无需注册。
            // WinTab 上下文仍打开（部分驱动支持），但不做鼠标桥接（避免干扰）
            crate::wintab::install(hwnd as isize);
        }
    }
}

/// 诊断统计：(指针消息数, 笔消息数, 是否已安装, 各类型直方图[指针/触摸/笔/鼠标])
pub fn stats() -> (usize, usize, bool, [usize; 5]) {
    let h = PTR_TYPES.lock().map(|h| *h).unwrap_or([0; 5]);
    (
        PTR_MSGS.load(Ordering::Relaxed),
        PEN_MSGS.load(Ordering::Relaxed),
        INSTALLED.load(Ordering::Relaxed) != 0,
        h,
    )
}

/// 读取当前笔状态：pen_active = 最近 3 秒内有笔事件
pub fn sample() -> (bool, PenSample) {
    install();
    // 优先 WinTab（主流绘画软件通道；独立线程，无窗口过程拦截风险）
    let (wt_active, wt_pressure, wt_tx, wt_ty, wt_contact) = crate::wintab::sample();
    if wt_active {
        return (
            true,
            PenSample {
                pressure: wt_pressure.max(0.01),
                tilt_x: wt_tx,
                tilt_y: wt_ty,
                in_contact: wt_contact,
                ..Default::default()
            },
        );
    }
    if let Ok(st) = PEN.lock() {
        let now = now_ms();
        let fresh = now.saturating_sub(st.sample.last_ts) < 3000;
        (st.seen && fresh, st.sample)
    } else {
        (false, PenSample::default())
    }
}
