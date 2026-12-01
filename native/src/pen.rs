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
    WM_POINTERDOWN, WM_POINTERUPDATE, WM_POINTERUP,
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
static RAW_INPUT_COUNT: AtomicUsize = AtomicUsize::new(0);
/// 各指针类型消息数（索引 = POINTER_INPUT_TYPE: 1..4）
static PTR_TYPES: Mutex<[usize; 5]> = Mutex::new([0; 5]);
/// 已挂载窗口数
static WINCOUNT: AtomicUsize = AtomicUsize::new(0);
/// 子类收到的消息总数（任意消息）
static MSG_TOTAL: AtomicUsize = AtomicUsize::new(0);
/// 各 WM_POINTER 消息计数：DOWN/UPDATE/UP/ENTER/LEAVE/其他
static MSG_HIST: Mutex<[usize; 6]> = Mutex::new([0; 6]);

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
        MSG_TOTAL.fetch_add(1, Ordering::Relaxed);
        // WinTab 数据包消息（国产驱动）
        if msg == crate::wintab::WT_PACKET {
            crate::wintab::handle_packet(l, w);
        }
        // Raw Input（笔/触摸原始报文）
        if msg == 0x00FF {
            let n = RAW_INPUT_COUNT.fetch_add(1, Ordering::Relaxed);
            if n < 5 {
                let _ = std::fs::write(
                    "F:\\temp\\pen-wminput.log",
                    format!("收到 WM_INPUT #{n} lparam={l}"),
                );
            }
            crate::rawpen::handle_wm_input(l);
        }

        if matches!(msg, 0x0246 | 0x0245 | 0x0247 | 0x0249 | 0x024A | 0x0240) {
            if let Ok(mut h) = MSG_HIST.lock() {
                let idx = match msg {
                    0x0246 => 0, // DOWN
                    0x0245 => 1, // UPDATE
                    0x0247 => 2, // UP
                    0x0249 => 3, // ENTER
                    0x024A => 4, // LEAVE
                    _ => 5,      // TOUCH 等
                };
                h[idx] += 1;
            }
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
                // 不依赖类型码：任何指针消息都尝试读笔信息（部分驱动类型上报不标准）
                {
                    let mut info: POINTER_PEN_INFO = std::mem::zeroed();
                    if GetPointerPenInfo(pid, &mut info) != 0 {
                        PEN_MSGS.fetch_add(1, Ordering::Relaxed);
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

/// 查找主窗口（懒创建捕获层用）
pub fn main_window() -> isize {
    unsafe {
        // 动态解析（此版本此前已验证可拿到句柄）
        type Find = unsafe extern "system" fn(*const u16, *const u16) -> isize;
        let f: Find = std::mem::transmute(dll_addr("user32.dll", b"FindWindowW"));
        if f as usize != 0 {
            let title: Vec<u16> = "MENGAYING\0".encode_utf16().collect();
            let h = f(std::ptr::null(), title.as_ptr());
            if h != 0 {
                return h;
            }
        }
        // 兜底：本进程面积最大的窗口
        type EnumProc = unsafe extern "system" fn(isize, isize) -> i32;
        type EnumWindows = unsafe extern "system" fn(EnumProc, isize) -> i32;
        type GetPid = unsafe extern "system" fn(isize, *mut u32) -> u32;
        type GetRect = unsafe extern "system" fn(isize, *mut [i32; 4]) -> i32;
        let eu: EnumWindows = std::mem::transmute(dll_addr("user32.dll", b"EnumWindows"));
        let gp: GetPid = std::mem::transmute(dll_addr("user32.dll", b"GetWindowThreadProcessId"));
        let gr: GetRect = std::mem::transmute(dll_addr("user32.dll", b"GetWindowRect"));
        if eu as usize == 0 || gp as usize == 0 || gr as usize == 0 {
            return 0;
        }
        let mut ctx = Ctx {
            gp,
            gr,
            my_pid: std::process::id(),
            best: 0,
            best_area: -1,
        };
        let _ = eu(enum_cb, &mut ctx as *mut Ctx as isize);
        ctx.best
    }
}
struct Ctx {
    gp: unsafe extern "system" fn(isize, *mut u32) -> u32,
    gr: unsafe extern "system" fn(isize, *mut [i32; 4]) -> i32,
    my_pid: u32,
    best: isize,
    best_area: i64,
}

unsafe extern "system" fn enum_cb(hwnd: isize, lparam: isize) -> i32 {
    let ctx = &mut *(lparam as *mut Ctx);
    let mut pid: u32 = 0;
    (ctx.gp)(hwnd, &mut pid as *mut u32);
    if pid == ctx.my_pid {
        let mut r = [0i32; 4];
        (ctx.gr)(hwnd, &mut r);
        let area = ((r[2] - r[0]) as i64) * ((r[3] - r[1]) as i64);
        if area > ctx.best_area {
            ctx.best_area = area;
            ctx.best = hwnd;
        }
    }
    1
}

/// 子类是否已挂载
#[allow(dead_code)]
pub fn is_installed() -> bool {
    INSTALLED.load(Ordering::Relaxed) != 0
}

/// 直接对指定窗口挂载子类（由外部拿到的可靠句柄使用）
pub fn install_on(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    if INSTALLED.swap(1, Ordering::Relaxed) != 0 {
        return; // 只挂载一次
    }
    unsafe {
        type SetSub = unsafe extern "system" fn(isize, usize, usize, usize) -> i32;
        let f: SetSub = std::mem::transmute(dll_addr("comctl32.dll", b"SetWindowSubclass"));
        if f as usize == 0 {
            return;
        }
        let proc_ptr = pen_subclass as *const () as usize;
        static SUB_ID: AtomicUsize = AtomicUsize::new(1);
        let id = SUB_ID.fetch_add(1, Ordering::Relaxed);
        let ok = f(hwnd, proc_ptr, id, 0);
        let _ = std::fs::write("F:\\temp\\pen-subclass.log", format!("install_on hwnd={hwnd} ok={ok}"));
        if ok != 0 {
            WINCOUNT.store(1, Ordering::Relaxed);
        } else {
            INSTALLED.store(0, Ordering::Relaxed); // 失败允许下次重试
        }
    }
}

/// 暴露 FindWindowW 地址（供笔捕获层定位主窗口）
#[allow(dead_code)]
pub fn find_window_proc() -> usize {
    dll_addr("user32.dll", b"FindWindowW")
}

/// 懒安装：枚举本进程所有顶层窗口，逐个 SetWindowSubclass
/// （winit 可能创建多个窗口，FindWindow 可能找到错误的那个）
pub fn install() {

    if INSTALLED.swap(1, Ordering::Relaxed) != 0 {
        return;
    }
    unsafe {
        type EnumProc = unsafe extern "system" fn(isize, isize) -> i32;
        type EnumWindows = unsafe extern "system" fn(EnumProc, isize) -> i32;
        type GetPid = unsafe extern "system" fn(isize, *mut u32) -> u32;
        type SetSub = unsafe extern "system" fn(isize, usize, usize, usize) -> i32;
        let lib = LoadLibraryW("user32.dll\0".encode_utf16().collect::<Vec<u16>>().as_ptr());
        if lib.is_null() {
            INSTALLED.store(0, Ordering::Relaxed);
            return;
        }
        let p_enum = GetProcAddress(lib, b"EnumWindows\0".as_ptr());
        let p_pid = GetProcAddress(lib, b"GetWindowThreadProcessId\0".as_ptr());
        let Some(p_enum) = p_enum else {
            INSTALLED.store(0, Ordering::Relaxed);
            return;
        };
        let Some(p_pid) = p_pid else {
            INSTALLED.store(0, Ordering::Relaxed);
            return;
        };
        let clib = LoadLibraryW("comctl32.dll\0".encode_utf16().collect::<Vec<u16>>().as_ptr());
        if clib.is_null() {
            INSTALLED.store(0, Ordering::Relaxed);
            return;
        }
        let p_set = GetProcAddress(clib, b"SetWindowSubclass\0".as_ptr());
        let Some(p_set) = p_set else {
            INSTALLED.store(0, Ordering::Relaxed);
            return;
        };
        let enum_w: EnumWindows = std::mem::transmute(p_enum);
        let get_pid: GetPid = std::mem::transmute(p_pid);
        let set_sub: SetSub = std::mem::transmute(p_set);
        let my_pid = std::process::id();
        let proc_ptr = pen_subclass as *const () as usize;
        let mut count: usize = 0;
        let _ = count;
        unsafe extern "system" fn cb(hwnd: isize, lparam: isize) -> i32 {
            let ctx = &mut *(lparam as *mut (GetPid, SetSub, u32, usize, usize));
            let (get_pid, set_sub, pid, proc_ptr, count) = ctx;
            let mut win_pid: u32 = 0;
            get_pid(hwnd, &mut win_pid as *mut u32);
            if win_pid == *pid && hwnd != 0 {
                let ok = set_sub(hwnd, *proc_ptr, WINCOUNT.fetch_add(1, Ordering::Relaxed) + 1, 0);
                if ok != 0 {
                    *count += 1;
                }
                // 关键：winit 创建窗口时调用了 RegisterTouchWindow(TWF_WANTPALM)，
                // 这会把窗口切到传统 WM_TOUCH 模式并抑制 WM_POINTER 笔消息。
                // 这里用 flags=0 注销触摸注册，恢复 WM_POINTER 投递。
                type RegTouch = unsafe extern "system" fn(isize, u32) -> i32;
                static RT: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
                let rt = *RT.get_or_init(|| {
                    let lib = LoadLibraryW("user32.dll\0".encode_utf16().collect::<Vec<u16>>().as_ptr());
                    if lib.is_null() { return 0; }
                    GetProcAddress(lib, b"RegisterTouchWindow\0".as_ptr()).map(|f| f as usize).unwrap_or(0)
                });
                if rt != 0 {
                    let f: RegTouch = std::mem::transmute(rt);
                    let _ = f(hwnd, 0);
                }
                // 只把【笔】输入重定向到本窗口（PT_PEN=3），鼠标保持传统消息不受影响
                type RegPtr = unsafe extern "system" fn(isize, u32) -> i32;
                static RP: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
                let rp = *RP.get_or_init(|| {
                    let lib = LoadLibraryW("user32.dll\0".encode_utf16().collect::<Vec<u16>>().as_ptr());
                    if lib.is_null() { return 0; }
                    GetProcAddress(lib, b"RegisterPointerInputTarget\0".as_ptr()).map(|f| f as usize).unwrap_or(0)
                });
                if rp != 0 {
                    let f: RegPtr = std::mem::transmute(rp);
                    let _ = f(hwnd, 3); // PT_PEN
                }
            }
            1
        }

        let mut ctx = (get_pid, set_sub, my_pid, proc_ptr, 0usize);
        let _ = enum_w(cb, &mut ctx as *mut _ as isize);
        count = ctx.4;
        if count == 0 {
            INSTALLED.store(0, Ordering::Relaxed);
        } else {
            WINCOUNT.store(count, Ordering::Relaxed);
            // WinTab 线程（独立窗口/线程，不受此处影响）
            crate::wintab::install(0);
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

/// (窗口数, 消息直方图[下/移/上/入/离/触])
pub fn win_stats() -> (usize, [usize; 6]) {
    (
        WINCOUNT.load(Ordering::Relaxed),
        MSG_HIST.lock().map(|h| *h).unwrap_or([0; 6]),
    )
}

/// 子类消息总数
pub fn msg_total() -> usize {
    MSG_TOTAL.load(Ordering::Relaxed)
}

/// 读取当前笔状态：pen_active = 最近 3 秒内有笔事件
pub fn sample() -> (bool, PenSample) {
    install();
    // 优先：Raw Input 解析出的笔压力
    let (rp_ok, rp_pressure) = crate::rawpen::pen_pressure();
    if rp_ok && rp_pressure > 0.0 {
        return (
            true,
            PenSample {
                pressure: rp_pressure.max(0.01),
                in_contact: rp_pressure > 0.02,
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
