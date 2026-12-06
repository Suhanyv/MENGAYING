//! Raw Input 笔检测（RIDEV_INPUTSINK：不受前台/命中测试影响，始终接收）
//! 1) 后台线程轮询主窗口句柄 → 注册数字化器用法页
//! 2) UI 线程把句柄取走挂载窗口子类（SetWindowSubclass 必须在窗口线程调用）
//! 3) 子类收到 WM_INPUT → 解析 HID 报文（压力/位置）→ 供画笔使用

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;

use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};

#[repr(C)]
struct RawInputDevice {
    usage_page: u16,
    usage: u16,
    flags: u32,
    hwnd_target: isize,
}

#[repr(C)]
struct RawInputHeader {
    dw_type: u32,
    dw_size: u32,
    h_device: isize,
    w_param: usize,
}

/// 注册结果：0=未注册 1=成功 2=失败
static REG_OK: AtomicUsize = AtomicUsize::new(0);
static COUNT_HID: AtomicUsize = AtomicUsize::new(0);
static COUNT_OTHER: AtomicUsize = AtomicUsize::new(0);
static LAST_REPORT: Mutex<String> = Mutex::new(String::new());

/// 主窗口句柄（后台线程查到后供 UI 线程挂子类）
pub static MAIN_HWND: AtomicUsize = AtomicUsize::new(0);

/// 解析出的压力/位置
static PEN_PRESSURE_BITS: AtomicUsize = AtomicUsize::new(0);
static PEN_X: AtomicUsize = AtomicUsize::new(0);
static PEN_Y: AtomicUsize = AtomicUsize::new(0);
static PEN_SEQ: AtomicUsize = AtomicUsize::new(0);
/// 观测到的最大原始压力（自校准用）
static MAX_RAW_PRESSURE: AtomicUsize = AtomicUsize::new(0);
/// 最近一次原始压力（调试）
static LAST_RAW_PRESSURE: AtomicUsize = AtomicUsize::new(0);
static LAST_MS: AtomicU64 = AtomicU64::new(0);
/// 压感曲线指数（由 UI 设置）
static GAMMA_BITS: AtomicUsize = AtomicUsize::new(0);

/// 设置压感曲线指数（0.4 灵敏 ~ 1.5 平缓）
pub fn set_gamma(g: f32) {
    GAMMA_BITS.store(g.clamp(0.2, 3.0).to_bits() as usize, Ordering::Relaxed);
}

fn gamma() -> f32 {
    let bits = GAMMA_BITS.load(Ordering::Relaxed) as u32;
    let g = f32::from_bits(bits);
    if g > 0.01 {
        g
    } else {
        0.75
    }
}

fn log(msg: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open("F:\\temp\\rawpen.log")
    {
        let _ = writeln!(f, "{msg}");
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// 后台安装：等窗口就绪 → 记录句柄 → 注册 Raw Input
pub fn install_async() {
    static STARTED: AtomicUsize = AtomicUsize::new(0);
    if STARTED.swap(1, Ordering::Relaxed) != 0 {
        return;
    }
    std::thread::Builder::new()
        .name("rawpen-init".into())
        .spawn(|| loop {
            let h = crate::pen::main_window();
            if h != 0 {
                MAIN_HWND.store(h as usize, Ordering::Relaxed);
                if REG_OK.load(Ordering::Relaxed) != 1 {
                    register(h);
                }
                if REG_OK.load(Ordering::Relaxed) == 1 {
                    break;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        })
        .ok();
}

#[allow(dead_code)]
pub fn register_on(hwnd: isize) {
    register(hwnd);
}

fn register(hwnd: isize) {
    unsafe {
        let lib = LoadLibraryA(b"user32.dll\0".as_ptr());
        if lib.is_null() {
            return;
        }
        // 注意：RegisterRawInputDevices 是 3 个参数（第三是 cbSize）
        type Reg = unsafe extern "system" fn(*const RawInputDevice, u32, u32) -> i32;
        let Some(p) = GetProcAddress(lib, b"RegisterRawInputDevices\0".as_ptr()) else {
            return;
        };
        let reg: Reg = std::mem::transmute(p);
        let mut ok_count = 0;
        for (page, usage) in [
            (0x0Du16, 0x02u16), // 数字化器-笔
            (0x0Du16, 0x04u16), // 数字化器-触摸屏
            (0x0Du16, 0x01u16), // 数字化器-指针
            (0x0Du16, 0x05u16), // 数字化器-触摸板
        ] {
            let dev = RawInputDevice {
                usage_page: page,
                usage,
                flags: 0x0100, // RIDEV_INPUTSINK
                hwnd_target: hwnd,
            };
            let ok = reg(
                &dev as *const RawInputDevice,
                1,
                std::mem::size_of::<RawInputDevice>() as u32,
            );
            let err = GetLastError();
            log(&format!(
                "注册 page=0x{page:04X} usage=0x{usage:02X} -> {ok} err={err}"
            ));
            if ok != 0 {
                ok_count += 1;
            }
        }
        REG_OK.store(if ok_count > 0 { 1 } else { 2 }, Ordering::Relaxed);
        log(&format!("注册完成：{ok_count} 个用法页，hwnd={hwnd}"));
    }
}

/// 处理 WM_INPUT（由 pen 窗口子类转发）
pub fn handle_wm_input(lparam: isize) {
    static ENTRY: AtomicUsize = AtomicUsize::new(0);
    let ec = ENTRY.fetch_add(1, Ordering::Relaxed);
    if ec < 6 {
        log(&format!("handle_wm_input 被调用 #{ec} lparam={lparam}"));
    }
    unsafe {
        let lib = LoadLibraryA(b"user32.dll\0".as_ptr());
        if lib.is_null() {
            return;
        }
        type GetData = unsafe extern "system" fn(isize, u32, *mut core::ffi::c_void, *mut u32, u32) -> u32;
        let Some(p) = GetProcAddress(lib, b"GetRawInputData\0".as_ptr()) else {
            return;
        };
        let get: GetData = std::mem::transmute(p);
        const RID_INPUT: u32 = 0x1000_0003;
        let hdr_size = std::mem::size_of::<RawInputHeader>() as u32;
        // ① 先以 pData=NULL 查询所需大小（官方规范）
        let mut size: u32 = 0;
        let rc0 = get(lparam, RID_INPUT, std::ptr::null_mut(), &mut size, hdr_size);
        if rc0 == u32::MAX || size == 0 || size > 16384 {
            static FAILS: AtomicUsize = AtomicUsize::new(0);
            if FAILS.fetch_add(1, Ordering::Relaxed) < 5 {
                log(&format!("大小查询失败 rc=0x{rc0:X} size={size}"));
            }
            return;
        }
        // ② 整体读取
        let mut buf = vec![0u8; size as usize];
        let rc1 = get(
            lparam,
            RID_INPUT,
            buf.as_mut_ptr() as *mut _,
            &mut size,
            hdr_size,
        );
        if rc1 == u32::MAX {
            log("读取失败");
            return;
        }
        let hdr: RawInputHeader = std::ptr::read_unaligned(buf.as_ptr() as *const RawInputHeader);        // dwType: 0=mouse 1=keyboard 2=HID
        let total = COUNT_HID.load(Ordering::Relaxed) + COUNT_OTHER.load(Ordering::Relaxed);
        if total < 12 {
            // RAWMOUSE 细节：usFlags@20, ulExtraInformation/ui32@24, lLastX@28, lLastY@32
            let mut detail = String::new();
            if hdr.dw_type == 0 && buf.len() >= 36 {
                let us_flags = u16::from_le_bytes([buf[20], buf[21]]);
                let extra = u32::from_le_bytes([buf[24], buf[25], buf[26], buf[27]]);
                let lx = i32::from_le_bytes([buf[28], buf[29], buf[30], buf[31]]);
                let ly = i32::from_le_bytes([buf[32], buf[33], buf[34], buf[35]]);
                detail = format!(" RAWMOUSE flags=0x{us_flags:04X} extra=0x{extra:08X} lx={lx} ly={ly}");
            }
            log(&format!("WM_INPUT dwType={}{detail}", hdr.dw_type));
        }
        if hdr.dw_type != 2 {
            COUNT_OTHER.fetch_add(1, Ordering::Relaxed);
            return;
        }
        let n = COUNT_HID.fetch_add(1, Ordering::Relaxed);
        let off = hdr_size as usize;
        if buf.len() < off + 9 {
            return;
        }
        let size_hid = u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]]);
        let data = &buf[off + 8..];
        let hex: String = data
            .iter()
            .take(24)
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join(" ");
        if let Ok(mut l) = LAST_REPORT.lock() {
            *l = format!("sizeHid={size_hid} [{hex}]");
        }
        // 解析：[按键, Xlo, Xhi, Ylo, Yhi, Plo, Phi, ...]
        if data.len() >= 7 {
            let press = u16::from_le_bytes([data[5], data[6]]);
            let x = u16::from_le_bytes([data[1], data[2]]);
            let y = u16::from_le_bytes([data[3], data[4]]);
            // 自校准：跟踪观测到的最大压力值
            let prev_max = MAX_RAW_PRESSURE.load(Ordering::Relaxed);
            if press as usize > prev_max {
                MAX_RAW_PRESSURE.store(press as usize, Ordering::Relaxed);
            }
            let max_seen = MAX_RAW_PRESSURE.load(Ordering::Relaxed).max(1023) as f32;
            LAST_RAW_PRESSURE.store(press as usize, Ordering::Relaxed);
            // 低压增强曲线（0.75 次方）：轻触也能有响应
            let linear = (press as f32 / max_seen).clamp(0.0, 1.0);
            let curved = linear.powf(gamma());
            // EMA 平滑（0.6 新值 + 0.4 旧值）：避免压力抖动
            let prev = f32::from_bits(PEN_PRESSURE_BITS.load(Ordering::Relaxed) as u32);
            let norm = if prev > 0.0 { prev * 0.4 + curved * 0.6 } else { curved };
            PEN_PRESSURE_BITS.store(norm.clamp(0.0, 1.0).to_bits() as usize, Ordering::Relaxed);
            PEN_X.store(x as usize, Ordering::Relaxed);
            PEN_Y.store(y as usize, Ordering::Relaxed);
            PEN_SEQ.fetch_add(1, Ordering::Relaxed);
            LAST_MS.store(now_ms(), Ordering::Relaxed);
            if n < 40 {
                log(&format!(
                    "#{n} 解析 x={x} y={y} 压力原始={press} 最大={max_seen:.0} 归一={norm:.3} 按键={:02X} [{hex}]",
                    data[0]
                ));
            }
        } else if n < 20 {
            log(&format!("#{n} HID sizeHid={size_hid} 数据过短 [{hex}]"));
        }
    }
}

/// 压力采样：(有效, 压力 0..1)
pub fn pen_pressure() -> (bool, f32) {
    if PEN_SEQ.load(Ordering::Relaxed) == 0 {
        return (false, 0.0);
    }
    let last = LAST_MS.load(Ordering::Relaxed);
    if last == 0 || now_ms().saturating_sub(last) > 400 {
        return (false, 0.0);
    }
    let bits = PEN_PRESSURE_BITS.load(Ordering::Relaxed) as u32;
    (true, f32::from_bits(bits).clamp(0.0, 1.0))
}

/// 压感诊断：(最近原始压力, 观测最大, 归一化压力)
pub fn pressure_debug() -> (u32, u32, f32) {
    let last = LAST_RAW_PRESSURE.load(Ordering::Relaxed) as u32;
    let max = MAX_RAW_PRESSURE.load(Ordering::Relaxed) as u32;
    let bits = PEN_PRESSURE_BITS.load(Ordering::Relaxed) as u32;
    (last, max, f32::from_bits(bits))
}

/// 重置压感自校准
pub fn reset_calibration() {
    MAX_RAW_PRESSURE.store(0, Ordering::Relaxed);
}

/// (注册结果, HID 报文数, 其他报文数)
pub fn stats() -> (usize, usize, usize) {
    (
        REG_OK.load(Ordering::Relaxed),
        COUNT_HID.load(Ordering::Relaxed),
        COUNT_OTHER.load(Ordering::Relaxed),
    )
}
