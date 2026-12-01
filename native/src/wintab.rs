//! WinTab 数位板输入（参考 Krita / GIMP / Photoshop 的实现方式）：
//! 独立线程创建隐藏窗口 + 消息泵，WTOpen 后由 WT_PACKET 驱动，
//! 压力/倾斜/接触写入原子变量，主线程通过 sample() 读取。
//!
//! 关键点（旧实现的两个致命错误已修正）：
//! 1. PK_* 位值必须用 wintab.h 的标准小位值（PK_BUTTONS=0x40, PK_X=0x80,
//!    PK_Y=0x100, PK_NORMAL_PRESSURE=0x400, PK_ORIENTATION=0x1000）
//! 2. LOGCONTEXT 必须使用默认对齐（repr(C) 无 pack），x64 下 HWND 在偏移 56

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::OnceLock;

use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};

// ---- wintab.h 标准位值 ----
const PK_CURSOR: u32 = 0x0020;
const PK_BUTTONS: u32 = 0x0040;
const PK_X: u32 = 0x0080;
const PK_Y: u32 = 0x0100;
const PK_NORMAL_PRESSURE: u32 = 0x0400;
const PK_ORIENTATION: u32 = 0x1000;

// ---- wintab.h 类别/索引（注意：DVC_* 是小数字）----
const WTI_DEFCONTEXT: u32 = 3;
#[allow(dead_code)]
const WTI_DEVICES: u32 = 100;
#[allow(dead_code)]
const DVC_X: u32 = 3;
#[allow(dead_code)]
const DVC_Y: u32 = 4;
#[allow(dead_code)]
const DVC_NPRESSURE: u32 = 9;

const CXO_SYSTEM: u32 = 0x8000;
const CXO_MESSAGES: u32 = 0x0004;
const WT_DEFBASE: u32 = 0x7FF0;


/// WT_PACKET 消息值（MsgBase + 0）
pub const WT_PACKET: u32 = 0x400 + WT_DEFBASE;
const WT_PROXIMITY: u32 = 0x400 + WT_DEFBASE + 1;

/// 打开结果：0=未尝试 1=成功 2=WTInfoA 失败 3=WTOpen 失败 4=函数缺失
pub static OPEN_RESULT: AtomicUsize = AtomicUsize::new(0);

static PKT_COUNT: AtomicUsize = AtomicUsize::new(0);
static PROXIMITY: AtomicBool = AtomicBool::new(false);
static PRESSURE_BITS: AtomicU32 = AtomicU32::new(0);
static TILT_X_BITS: AtomicU32 = AtomicU32::new(0);
static TILT_Y_BITS: AtomicU32 = AtomicU32::new(0);
static IN_CONTACT: AtomicBool = AtomicBool::new(false);
static LAST_MS: AtomicU64 = AtomicU64::new(0);
static MAX_PRESSURE: AtomicU32 = AtomicU32::new(1024);
static STARTED: AtomicBool = AtomicBool::new(false);
/// 最近包里的屏幕坐标（调试用）
static POS_X: AtomicU32 = AtomicU32::new(0);
static POS_Y: AtomicU32 = AtomicU32::new(0);
static LAST_DOWN: AtomicBool = AtomicBool::new(false);
static BRIDGE: AtomicBool = AtomicBool::new(true);

/// LOGCONTEXT（必须默认对齐，按 wintab.h 字段顺序）
#[repr(C)]
struct LogContext {
    name: [u8; 40],
    options: u32,
    status: u32,
    locks: u32,
    msg_base: u32,
    device: isize,
    pkt_rate: u32,
    pkt_data: u32,
    pkt_mode: u32,
    move_mask: u32,
    btn_dn_mask: u32,
    btn_up_mask: u32,
    in_org: [i32; 3],
    in_ext: [i32; 3],
    out_org: [i32; 3],
    out_ext: [i32; 3],
    sens: [u32; 3],
    sys_mode: i32,
    sys_org: [i32; 2],
    sys_ext: [i32; 2],
    sys_sens: [u32; 2],
}



/// 数据包（字段顺序必须按 PK 位值升序排列）
#[repr(C)]
struct Packet {
    cursor: u32,
    buttons: u32,
    x: u32,
    y: u32,
    pressure: u32,
    orientation: [i32; 3],
}

// ---- 动态函数表 ----
type WtInfoA = unsafe extern "system" fn(u32, u32, *mut core::ffi::c_void) -> u32;
type WtOpenA = unsafe extern "system" fn(isize, *mut LogContext, i32) -> isize;
type WtPacket = unsafe extern "system" fn(isize, u32, *mut core::ffi::c_void) -> i32;

struct Api {
    info: WtInfoA,
    open: WtOpenA,
    packet: WtPacket,
}

fn api() -> &'static Option<Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let h = LoadLibraryA(b"wintab32.dll\0".as_ptr());
        if h.is_null() {
            return None;
        }
        let info = GetProcAddress(h, b"WTInfoA\0".as_ptr());
        let open = GetProcAddress(h, b"WTOpenA\0".as_ptr());
        let packet = GetProcAddress(h, b"WTPacket\0".as_ptr());
        match (info, open, packet) {
            (Some(i), Some(o), Some(p)) => Some(Api {
                info: std::mem::transmute(i),
                open: std::mem::transmute(o),
                packet: std::mem::transmute(p),
            }),
            _ => None,
        }
    })
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// 处理一个 WT_PACKET（消息泵线程内调用）
fn on_packet(ctx: isize, id: u32) {
    let Some(a) = api().as_ref() else { return };
    let mut pkt: Packet = unsafe { std::mem::zeroed() };
    let ok = unsafe { (a.packet)(ctx, id, &mut pkt as *mut Packet as *mut _) };
    if ok == 0 {
        return;
    }
    PKT_COUNT.fetch_add(1, Ordering::Relaxed);
    let max = MAX_PRESSURE.load(Ordering::Relaxed).max(1) as f32;
    let pressure = (pkt.pressure as f32 / max).clamp(0.0, 1.0);
    let az = pkt.orientation[0] as f32 / 10.0;
    let alt = pkt.orientation[1] as f32 / 10.0;
    let elev = (90.0 - alt).clamp(-60.0, 60.0);
    let tx = (az.to_radians().sin() * elev).clamp(-90.0, 90.0);
    let ty = (az.to_radians().cos() * elev).clamp(-90.0, 90.0);
    PRESSURE_BITS.store(pressure.to_bits(), Ordering::Relaxed);
    TILT_X_BITS.store(tx.to_bits(), Ordering::Relaxed);
    TILT_Y_BITS.store(ty.to_bits(), Ordering::Relaxed);
    // 笔尖按下 = PK_BUTTONS bit0
    let down = (pkt.buttons & 0x01) != 0;
    IN_CONTACT.store(down || pressure > 0.02, Ordering::Relaxed);
    LAST_MS.store(now_ms(), Ordering::Relaxed);
    POS_X.store(pkt.x, Ordering::Relaxed);
    POS_Y.store(pkt.y, Ordering::Relaxed);

    // 位置/按键桥接：手绘模式下驱动不移动系统光标，由 WinTab 包驱动光标与点击
    if BRIDGE.load(Ordering::Relaxed) {
        set_cursor_pos(pkt.x as i32, pkt.y as i32);
        let was = LAST_DOWN.swap(down, Ordering::Relaxed);
        if down != was {
            mouse_event(if down { 0x0002 } else { 0x0004 });
        }
    }
}

/// 调用 user32 函数（动态加载）
fn user32_call(name: &'static [u8], args_kind: u8) -> usize {
    let _ = args_kind;
    unsafe {
        let lib = LoadLibraryA(b"user32.dll\0".as_ptr());
        if lib.is_null() {
            return 0;
        }
        GetProcAddress(lib, name.as_ptr())
            .map(|f| f as usize)
            .unwrap_or(0)
    }
}

fn set_cursor_pos(x: i32, y: i32) {
    type F = unsafe extern "system" fn(i32, i32) -> i32;
    static P: OnceLock<usize> = OnceLock::new();
    let p = *P.get_or_init(|| user32_call(b"SetCursorPos\0", 0));
    if p == 0 {
        return;
    }
    let f: F = unsafe { std::mem::transmute(p) };
    unsafe {
        f(x, y);
    }
}

fn mouse_event(flags: u32) {
    type F = unsafe extern "system" fn(u32, i32, i32, u32, usize);
    static P: OnceLock<usize> = OnceLock::new();
    let p = *P.get_or_init(|| user32_call(b"mouse_event\0", 0));
    if p == 0 {
        return;
    }
    let f: F = unsafe { std::mem::transmute(p) };
    unsafe {
        f(flags, 0, 0, 0, 0);
    }
}

/// 桥接开关（调试用）
#[allow(dead_code)]
pub fn set_bridge(on: bool) {
    BRIDGE.store(on, Ordering::Relaxed);
}

/// (最近包的 x, y, 是否按下)
pub fn last_pos() -> (u32, u32, bool) {
    (
        POS_X.load(Ordering::Relaxed),
        POS_Y.load(Ordering::Relaxed),
        LAST_DOWN.load(Ordering::Relaxed),
    )
}

/// 启动 WinTab 线程（幂等）
pub fn install(_hwnd: isize) {
    if STARTED.swap(true, Ordering::Relaxed) {
        return;
    }
    std::thread::Builder::new()
        .name("wintab".into())
        .spawn(|| unsafe { run_wintab_thread() })
        .ok();
}

unsafe fn run_wintab_thread() {
    // 全部动态加载（避免 windows-sys 类型差异）
    type RegClass = unsafe extern "system" fn(*const core::ffi::c_void) -> u16;
    type CreateWin = unsafe extern "system" fn(
        u32, *const u16, *const u16, u32, i32, i32, i32, i32, isize, isize, isize, *const core::ffi::c_void,
    ) -> isize;
    type GetMsg = unsafe extern "system" fn(*mut Msg, isize, u32, u32) -> i32;
    type DispMsg = unsafe extern "system" fn(*const Msg) -> isize;
    type TransMsg = unsafe extern "system" fn(*const Msg) -> i32;

    #[repr(C)]
    struct WndClassW {
        style: u32,
        lpfn_wnd_proc: Option<unsafe extern "system" fn(isize, u32, usize, isize) -> isize>,
        cb_cls_extra: i32,
        cb_wnd_extra: i32,
        h_instance: isize,
        h_icon: isize,
        h_cursor: isize,
        hbr_background: isize,
        lpsz_menu_name: *const u16,
        lpsz_class_name: *const u16,
    }
    #[repr(C)]
    struct Msg {
        hwnd: isize,
        message: u32,
        w_param: usize,
        l_param: isize,
        time: u32,
        pt_x: i32,
        pt_y: i32,
        l_private: u32,
    }

    let Some(a) = api().as_ref() else {
        OPEN_RESULT.store(4, Ordering::Relaxed);
        return;
    };
    let lib = LoadLibraryA(b"user32.dll\0".as_ptr());
    if lib.is_null() {
        OPEN_RESULT.store(4, Ordering::Relaxed);
        return;
    }
    let reg: RegClass = match GetProcAddress(lib, b"RegisterClassW\0".as_ptr()) {
        Some(f) => std::mem::transmute(f),
        None => {
            OPEN_RESULT.store(4, Ordering::Relaxed);
            return;
        }
    };
    let create: CreateWin = match GetProcAddress(lib, b"CreateWindowExW\0".as_ptr()) {
        Some(f) => std::mem::transmute(f),
        None => {
            OPEN_RESULT.store(4, Ordering::Relaxed);
            return;
        }
    };
    let get_msg: GetMsg = match GetProcAddress(lib, b"GetMessageW\0".as_ptr()) {
        Some(f) => std::mem::transmute(f),
        None => {
            OPEN_RESULT.store(4, Ordering::Relaxed);
            return;
        }
    };
    let trans_msg: TransMsg = match GetProcAddress(lib, b"TranslateMessage\0".as_ptr()) {
        Some(f) => std::mem::transmute(f),
        None => {
            OPEN_RESULT.store(4, Ordering::Relaxed);
            return;
        }
    };
    let disp_msg: DispMsg = match GetProcAddress(lib, b"DispatchMessageW\0".as_ptr()) {
        Some(f) => std::mem::transmute(f),
        None => {
            OPEN_RESULT.store(4, Ordering::Relaxed);
            return;
        }
    };

    let class_name: Vec<u16> = "MENGAYING_WinTab\0".encode_utf16().collect();
    let wc = WndClassW {
        style: 0,
        lpfn_wnd_proc: Some(default_wnd_proc),
        cb_cls_extra: 0,
        cb_wnd_extra: 0,
        h_instance: 0,
        h_icon: 0,
        h_cursor: 0,
        hbr_background: 0,
        lpsz_menu_name: std::ptr::null(),
        lpsz_class_name: class_name.as_ptr(),
    };
    reg(&wc as *const WndClassW as *const core::ffi::c_void);
    let hwnd = create(
        0,
        class_name.as_ptr(),
        class_name.as_ptr(),
        0,
        0,
        0,
        1,
        1,
        0,
        0,
        0,
        std::ptr::null(),
    );
    if hwnd == 0 {
        OPEN_RESULT.store(3, Ordering::Relaxed);
        return;
    }
    // 取默认上下文
    let mut lc: LogContext = std::mem::zeroed();
    let info_ok = (a.info)(WTI_DEFCONTEXT, 0, &mut lc as *mut LogContext as *mut _);
    if info_ok == 0 {
        OPEN_RESULT.store(2, Ordering::Relaxed);
        return;
    }
    lc.options |= CXO_SYSTEM | CXO_MESSAGES;
    lc.msg_base = WT_DEFBASE;
    lc.device = hwnd;
    lc.pkt_data = PK_CURSOR | PK_BUTTONS | PK_X | PK_Y | PK_NORMAL_PRESSURE | PK_ORIENTATION;
    lc.pkt_mode = 0;
    lc.move_mask = 0;
    lc.pkt_rate = 0;
    let ctx = (a.open)(hwnd, &mut lc, 1);
    if ctx == 0 {
        OPEN_RESULT.store(3, Ordering::Relaxed);
        return;
    }
    OPEN_RESULT.store(1, Ordering::Relaxed);
    // 消息泵
    let mut msg: Msg = std::mem::zeroed();
    loop {
        let r = get_msg(&mut msg, 0, 0, 0);
        if r <= 0 {
            break;
        }
        if msg.message == WT_PACKET {
            on_packet(msg.l_param, msg.w_param as u32);
            continue;
        }
        if msg.message == WT_PROXIMITY {
            PROXIMITY.store(msg.w_param != 0, Ordering::Relaxed);
            continue;
        }
        trans_msg(&msg);
        disp_msg(&msg);
    }
}

unsafe extern "system" fn default_wnd_proc(
    hwnd: isize,
    msg: u32,
    w: usize,
    l: isize,
) -> isize {
    type DefProc = unsafe extern "system" fn(isize, u32, usize, isize) -> isize;
    static DEF: OnceLock<usize> = OnceLock::new();
    let f = *DEF.get_or_init(|| {
        let lib = LoadLibraryA(b"user32.dll\0".as_ptr());
        if lib.is_null() {
            return 0;
        }
        GetProcAddress(lib, b"DefWindowProcW\0".as_ptr())
            .map(|p| p as usize)
            .unwrap_or(0)
    });
    if f == 0 {
        return 0;
    }
    let def: DefProc = std::mem::transmute(f);
    def(hwnd, msg, w, l)
}

/// 读取当前笔状态：(是否活跃, 压力, 倾斜x, 倾斜y, 是否接触)
#[allow(dead_code)]
pub fn sample() -> (bool, f32, f32, f32, bool) {
    let last = LAST_MS.load(Ordering::Relaxed);
    let fresh = last > 0 && now_ms().saturating_sub(last) < 400;
    let pressure = f32::from_bits(PRESSURE_BITS.load(Ordering::Relaxed));
    let tx = f32::from_bits(TILT_X_BITS.load(Ordering::Relaxed));
    let ty = f32::from_bits(TILT_Y_BITS.load(Ordering::Relaxed));
    let contact = IN_CONTACT.load(Ordering::Relaxed);
    (fresh, pressure, tx, ty, contact)
}

/// (是否已打开, 包计数)
pub fn stats() -> (bool, usize) {
    (
        OPEN_RESULT.load(Ordering::Relaxed) == 1,
        PKT_COUNT.load(Ordering::Relaxed),
    )
}

/// 兼容旧接口：WinTab 消息由内部线程处理，这里无需转发
pub fn handle_packet(_l: isize, _w: usize) {
    let _ = PROXIMITY.load(Ordering::Relaxed);
}
