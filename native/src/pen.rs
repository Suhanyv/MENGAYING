//! 数位板笔输入：子类化窗口过程捕获 WM_POINTER（压力/倾斜）。
//! 懒安装：首帧起用 FindWindowW 找到主窗口后替换 WNDPROC，消息全部转发。

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::UI::Input::Pointer::{
    GetPointerPenInfo, GetPointerType, POINTER_FLAG_INCONTACT, POINTER_PEN_INFO,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GWLP_WNDPROC, PT_PEN, WM_POINTERDOWN, WM_POINTERUPDATE, WM_POINTERUP,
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
/// 原窗口过程地址（0 = 未安装）
static ORIG_PROC: AtomicUsize = AtomicUsize::new(0);

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// 动态获取 user32.dll 导出（windows-sys 0.59 移除的遗留 API）
fn user32_addr(name: &'static [u8]) -> usize {
    static USER32: AtomicUsize = AtomicUsize::new(0);
    let mut m = USER32.load(Ordering::Relaxed);
    if m == 0 {
        unsafe {
            let n: Vec<u16> = "user32.dll".encode_utf16().chain(std::iter::once(0)).collect();
            let h = LoadLibraryW(n.as_ptr());
            m = h as usize;
            USER32.store(m, Ordering::Relaxed);
        }
    }
    unsafe {
        let cname = name
            .iter()
            .copied()
            .chain(std::iter::once(0))
            .collect::<Vec<u8>>();
        GetProcAddress(m as *mut core::ffi::c_void, cname.as_ptr())
            .map(|f| f as usize)
            .unwrap_or(0)
    }
}

unsafe fn call_window_proc(proc_addr: usize, hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    type F = unsafe extern "system" fn(usize, HWND, u32, WPARAM, LPARAM) -> LRESULT;
    let f: F = std::mem::transmute(proc_addr);
    f(proc_addr, hwnd, msg, w, l)
}

unsafe extern "system" fn pen_wndproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if matches!(msg, WM_POINTERDOWN | WM_POINTERUPDATE | WM_POINTERUP) {
        let pid = w as u32;
        if (1..0xFFFF).contains(&pid) {
            let mut t: windows_sys::Win32::UI::WindowsAndMessaging::POINTER_INPUT_TYPE = 0;
            if GetPointerType(pid, &mut t) != 0 && t == PT_PEN {
                let mut info: POINTER_PEN_INFO = std::mem::zeroed();
                if GetPointerPenInfo(pid, &mut info) != 0 {
                    if let Ok(mut st) = PEN.lock() {
                        st.sample.pressure = (info.pressure as f32 / 1024.0).clamp(0.0, 1.0);
                        st.sample.tilt_x = info.tiltX as f32;
                        st.sample.tilt_y = info.tiltY as f32;
                        st.sample.in_contact =
                            (info.pointerInfo.pointerFlags & POINTER_FLAG_INCONTACT) != 0;
                        st.sample.last_ts = now_ms();
                        st.seen = true;
                    }
                }
            }
        }
    }
    let orig = ORIG_PROC.load(Ordering::Relaxed);
    if orig == 0 {
        return 0;
    }
    unsafe { call_window_proc(orig, hwnd, msg, w, l) }
}

/// 懒安装：找到主窗口后子类化（每帧尝试，直到成功）
pub fn install() {
    if ORIG_PROC.load(Ordering::Relaxed) != 0 {
        return;
    }
    unsafe {
        let title: Vec<u16> = "MENGAYING"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        type F = unsafe extern "system" fn(*const u16, *const u16) -> HWND;
        let find: F = std::mem::transmute(user32_addr(b"FindWindowW"));
        let hwnd = find(std::ptr::null(), title.as_ptr());
        if hwnd.is_null() {
            return;
        }
        type S = unsafe extern "system" fn(HWND, i32, usize) -> usize;
        let set_long: S = std::mem::transmute(user32_addr(b"SetWindowLongPtrW"));
        let new_proc = pen_wndproc as *const () as usize;
        let old = set_long(hwnd, GWLP_WNDPROC, new_proc);
        if old != 0 {
            ORIG_PROC.store(old, Ordering::Relaxed);
        }
    }
}

/// 读取当前笔状态：pen_active = 最近 3 秒内有笔事件
pub fn sample() -> (bool, PenSample) {
    install();
    if let Ok(st) = PEN.lock() {
        let now = now_ms();
        let fresh = now.saturating_sub(st.sample.last_ts) < 3000;
        (st.seen && fresh, st.sample)
    } else {
        (false, PenSample::default())
    }
}
