#![windows_subsystem = "windows"]

//! 只读镜像 MVP：把扩展屏（投影仪）的画面实时抓到一个主屏窗口里显示。
//!
//! 采集：Windows.Graphics.Capture 按显示器抓帧，GPU 直出，不回读 CPU
//! 渲染：D3D11 交换链 + D2D 缩放绘制
//! 操作回注（鼠标 / 键盘）：下一阶段
//!
//! 窗口没有系统标题栏：鼠标移到窗口最上面时显示自绘的工具条，可以拖动窗口、点按钮。
//! 快捷键只用功能键，避免和输入法冲突：F11 / 双击全屏，Esc 退出全屏，F9 置顶，F10 光标。
//! 工具条上的“关闭窗口”只关掉当前镜像窗口，程序继续留在系统托盘里：
//! 右键托盘图标可以新建镜像窗口或退出程序，双击托盘图标直接新建窗口。
//!
//! 用法：speaker [显示器序号]，不带参数时自动选第一块非主屏

use std::cell::RefCell;
use std::ffi::c_void;
use std::mem::{ManuallyDrop, size_of};
use std::ptr::null_mut;

mod icon_art;

use windows::core::{HSTRING, IInspectable, Interface, IUnknown, PCWSTR, Result, w};
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::{
    Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureAccess, GraphicsCaptureAccessKind,
    GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Security::Authorization::AppCapabilityAccess::AppCapabilityAccessStatus;
use windows::Win32::Foundation::{BOOL, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_IGNORE, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
    D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1,
    D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_ROUNDED_RECT, ID2D1Bitmap, ID2D1Bitmap1, ID2D1DeviceContext, ID2D1Factory1, ID2D1Image,
    ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC,
    ID3D11Texture2D,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
    IDWriteTextLayout,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_IGNORE, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_SCALING_NONE, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_FLIP_DISCARD,
    DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice, IDXGIFactory2, IDXGISurface, IDXGISwapChain1,
};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, EnumDisplayMonitors, GetDC, GetMonitorInfoW, HBITMAP, HDC, HMONITOR, MONITORINFO,
    MONITORINFOEXW, MONITOR_DEFAULTTONEAREST, MonitorFromWindow, ReleaseDC, UpdateWindow,
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_F10, VK_F11, VK_F9, VIRTUAL_KEY};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CS_DBLCLKS, CreateIconIndirect, CreatePopupMenu, CreateWindowExW,
    DefWindowProcW, DestroyMenu, DestroyWindow, DispatchMessageW, GetClientRect, GetCursorPos, GetMessageW,
    GetSystemMetrics, GetWindowRect, HICON, HMENU, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION,
    HTCLIENT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, HWND_NOTOPMOST, HWND_TOPMOST, IDC_ARROW,
    IDI_APPLICATION, ICONINFO, IsWindow, KillTimer,
    LoadCursorW, LoadIconW, MessageBoxW, MONITORINFOF_PRIMARY, MESSAGEBOX_STYLE, MF_CHECKED,
    MF_SEPARATOR, MF_STRING, MSG, MB_ICONERROR, MB_ICONQUESTION, MB_OK, MB_TOPMOST, MB_YESNO, IDYES,
    PostMessageW,
    PostQuitMessage, RegisterClassExW, SetForegroundWindow, SetTimer, SetWindowDisplayAffinity,
    SetWindowPos, ShowWindow, SIZE_MINIMIZED, SM_CXPADDEDBORDER, SM_CXSIZEFRAME, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_MINIMIZE, SW_SHOW, TPM_NONOTIFY, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WDA_EXCLUDEFROMCAPTURE, WINDOW_EX_STYLE,
    WINDOW_STYLE, WM_APP, WM_CLOSE,
    WM_DESTROY, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_NCHITTEST,
    WM_NCLBUTTONDBLCLK, WM_NCMOUSEMOVE, WM_RBUTTONUP, WM_SIZE, WM_SYSKEYDOWN, WM_TIMER, WNDCLASSEXW,
    WNDCLASS_STYLES, WS_EX_TOPMOST, WS_POPUP,
};

/// 采集到新帧后，由后台线程投递给 UI 线程重绘。
const WM_FRAME_ARRIVED: u32 = WM_APP + 1;
/// 窗口从最小化恢复后，延后一步重建采集会话。
const WM_RESUME_CAPTURE: u32 = WM_APP + 3;
/// 托盘图标发来的消息，lparam 是鼠标事件。
const WM_TRAY: u32 = WM_APP + 2;
const TRAY_ID: u32 = 1;
/// 启动时短暂显示工具条，提示它藏在窗口最上面。
const HINT_TIMER: usize = 1;
const HINT_MS: u32 = 2500;

/// 托盘菜单的命令号。
const CMD_NEW_WINDOW: usize = 1;
const CMD_QUIT: usize = 2;

/// 自绘工具条的尺寸（像素）。
const TOOLBAR_HEIGHT: f32 = 40.0;
/// 鼠标进入窗口顶部这个高度以内就显示工具条。
const TOOLBAR_TRIGGER: f32 = 60.0;
const TOOL_WIDTH: f32 = 88.0;
const TOOL_HEIGHT: f32 = 28.0;
const TOOL_GAP: f32 = 6.0;
const TOOL_MARGIN: f32 = 10.0;
/// 工具条显示期间定时检查光标位置：光标从工具条或缩放边框离开窗口时，系统不会发任何消息。
const TOOLBAR_TIMER: usize = 2;
const TOOLBAR_POLL_MS: u32 = 120;
/// 橙色外框：窗口没有系统边框，用它区分程序窗口和后面的桌面。
const BORDER_WIDTH: f32 = 4.0;
const BORDER_COLOR: (f32, f32, f32) = (1.0, 0.55, 0.0);

thread_local! {
    /// 每个镜像窗口一个 App，按窗口句柄查找。
    static APPS: RefCell<Vec<App>> = RefCell::new(Vec::new());
    /// 新建镜像窗口需要的显示器信息：窗口可能随时从托盘新建，不能靠 main 里的局部变量。
    static SETUP: RefCell<Option<Setup>> = RefCell::new(None);
    /// 启动时枚举到的全部显示器，供窗口里的"显示器"切换菜单列出。
    static MONITORS: RefCell<Vec<Monitor>> = RefCell::new(Vec::new());
    /// App 正被别的消息借用时收到的帧通知（菜单、拖动等嵌套消息循环里）。
    /// 这些帧不取走就会一直占着帧池的缓冲，采集随之彻底停摆，所以先记下来，借用结束后补发。
    static PENDING_FRAMES: RefCell<Vec<HWND>> = RefCell::new(Vec::new());
}

#[derive(Clone)]
struct Setup {
    target: Monitor,
    primary: Monitor,
    borderless: bool,
}

fn main() -> Result<()> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
    }

    if !GraphicsCaptureSession::IsSupported()? {
        fail("当前系统不支持 Windows.Graphics.Capture（需要 Windows 10 1903 及以上）");
    }

    let monitors = enumerate_monitors();
    if monitors.is_empty() {
        fail("没有找到任何显示器");
    }
    for (index, monitor) in monitors.iter().enumerate() {
        let (width, height) = monitor.size();
        let role = if monitor.primary { "主屏" } else { "扩展屏" };
        println!("[{index}] {} {width}x{height} ({role})", monitor.device);
    }

    let target = select_target(&monitors);
    let primary = monitors
        .iter()
        .find(|monitor| monitor.primary)
        .unwrap_or(&monitors[0]);
    let (width, height) = target.size();
    println!("镜像目标: {} {width}x{height}", target.device);
    println!("鼠标移到窗口最上面会显示工具条；快捷键: F11 / 双击 全屏 · Esc 退出全屏 · F9 置顶 · F10 光标");
    println!("关闭窗口后程序留在系统托盘：右键托盘图标可以新建镜像窗口或退出程序，双击图标直接新建窗口");

    // 无边框采集需要系统授权；拿不到时被抓屏幕四周会有一圈黄色细线。
    let borderless =
        GraphicsCaptureAccess::RequestAccessAsync(GraphicsCaptureAccessKind::Borderless)
            .and_then(|operation| operation.get())
            .is_ok_and(|status| status == AppCapabilityAccessStatus::Allowed);
    if borderless {
        println!("已关闭采集边框");
    } else {
        println!("未获得无边框采集权限，被抓屏幕边缘会显示黄色细线");
    }

    // 托盘图标挂在一个独立的隐藏窗口上：镜像窗口全部关掉以后图标还在，新窗口才能从托盘再打开。
    let tray = create_tray_window()?;
    add_tray_icon(tray);

    let setup = Setup { target: target.clone(), primary: primary.clone(), borderless };
    open_window(&setup)?;
    SETUP.with(|cell| *cell.borrow_mut() = Some(setup));
    MONITORS.with(|cell| *cell.borrow_mut() = monitors);

    let mut msg: MSG = unsafe { std::mem::zeroed() };
    unsafe {
        let null_hwnd: HWND = std::mem::zeroed();
        while GetMessageW(&mut msg, null_hwnd, 0, 0).as_bool() {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}

/// 新建一个镜像窗口：窗口、渲染器、采集会话各建一份，再登记进窗口列表。
fn open_window(setup: &Setup) -> Result<()> {
    let title = setup.target.title();
    let hwnd = create_window(&setup.target, &setup.primary, &title)?;
    // 后面任何一步失败都要把窗口收掉，否则会留下一个点不动也关不掉的空窗口。
    if let Err(error) = start_capture(hwnd, setup, title) {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        return Err(error);
    }
    Ok(())
}

/// 给已经建好的窗口接上渲染器和采集会话。
fn start_capture(hwnd: HWND, setup: &Setup, title: String) -> Result<()> {
    unsafe {
        SetTimer(hwnd, HINT_TIMER, HINT_MS, None);
    }
    let renderer = Renderer::new(hwnd)?;
    let capture = attach_capture(hwnd, &renderer, &setup.target, setup.borderless)?;

    APPS.with(|cell| {
        cell.borrow_mut().push(App {
            renderer,
            capture: Some(capture),
            frame: None,
            monitor: setup.target.clone(),
            borderless: setup.borderless,
            title,
            ui: UiState {
                toolbar: true,
                hover: None,
                fullscreen: false,
                topmost: true,
                cursor: true,
            },
            restore_rect: RECT { left: 0, top: 0, right: 0, bottom: 0 },
        });
    });
    Ok(())
}

/// 一个窗口的采集资源。最小化时整体丢弃以停止采集，还原时重建。
struct Capture {
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    _item: GraphicsCaptureItem,
}

/// 按显示器创建采集项、帧池与会话，并绑定 FrameArrived 回调。
fn attach_capture(
    hwnd: HWND,
    renderer: &Renderer,
    monitor: &Monitor,
    borderless: bool,
) -> Result<Capture> {
    let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
    let item: GraphicsCaptureItem = unsafe { interop.CreateForMonitor(monitor.handle) }?;
    let pool = Direct3D11CaptureFramePool::Create(
        &renderer.winrt_device,
        DirectXPixelFormat::B8G8R8A8UIntNormalized,
        2,
        item.Size()?,
    )?;
    let session = pool.CreateCaptureSession(&item)?;
    // 默认采集光标：演讲时需要看到投影屏上的指针位置。按 F10 可以关掉。
    session.SetIsCursorCaptureEnabled(true)?;
    if borderless {
        session.SetIsBorderRequired(false)?;
    }
    session.StartCapture()?;

    // FrameArrived 在后台线程触发，这里只投递消息，渲染统一在 UI 线程做。
    let hwnd_raw = hwnd.0;
    let handler = TypedEventHandler::<Direct3D11CaptureFramePool, IInspectable>::new(move |_, _| {
        let hwnd = HWND(hwnd_raw);
        unsafe {
            PostMessageW(hwnd, WM_FRAME_ARRIVED, WPARAM(0), LPARAM(0))?;
        }
        Ok(())
    });
    pool.FrameArrived(&handler)?;

    Ok(Capture { pool, session, _item: item })
}

/// 从托盘新建镜像窗口，镜像的还是启动时选定的屏幕。
fn open_new_window() {
    let setup = SETUP.with(|cell| cell.borrow().clone());
    let Some(setup) = setup else {
        return;
    };
    if let Err(error) = open_window(&setup) {
        eprintln!("新建镜像窗口失败: {error}");
    }
}

/// 退出整个程序：先关掉所有镜像窗口，再关掉托盘窗口，由它结束消息循环。
fn quit_app(tray: HWND) {
    unsafe {
        for hwnd in window_hwnds() {
            let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        let _ = PostMessageW(tray, WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}

fn fail(message: &str) -> ! {
    eprintln!("错误: {message}");
    message_box(&format!("启动失败：{message}"), MB_OK | MB_ICONERROR);
    std::process::exit(1);
}

/// TEMP-VERIFY: 临时诊断日志，验证完删除
fn dbg_log(s: &str) {
    use std::io::Write;
    let path = r"C:\Users\lvedbylove\AppData\Local\Temp\speaker_log.txt";
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{s}");
    }
}

#[derive(Clone)]
struct Monitor {
    handle: HMONITOR,
    rect: RECT,
    device: String,
    primary: bool,
}

impl Monitor {
    fn size(&self) -> (i32, i32) {
        (
            self.rect.right - self.rect.left,
            self.rect.bottom - self.rect.top,
        )
    }

    /// 窗口标题（同时画在工具条左边）。
    fn title(&self) -> String {
        let (width, height) = self.size();
        format!("Speaker 镜像 - {} {width}x{height}（只读）", self.device)
    }
}

fn enumerate_monitors() -> Vec<Monitor> {
    let mut monitors: Vec<Monitor> = Vec::new();
    unsafe {
        let null_hdc: HDC = std::mem::zeroed();
        EnumDisplayMonitors(
            null_hdc,
            None,
            Some(enum_monitor),
            LPARAM(&mut monitors as *mut Vec<Monitor> as isize),
        );
    }
    monitors
}

unsafe extern "system" fn enum_monitor(
    hmonitor: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    unsafe {
        let monitors = &mut *(lparam.0 as *mut Vec<Monitor>);
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(hmonitor, &mut info.monitorInfo).as_bool() {
            let end = info
                .szDevice
                .iter()
                .position(|&unit| unit == 0)
                .unwrap_or(info.szDevice.len());
            monitors.push(Monitor {
                handle: hmonitor,
                rect: info.monitorInfo.rcMonitor,
                device: String::from_utf16_lossy(&info.szDevice[..end]),
                primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
            });
        }
        BOOL(1)
    }
}

fn select_target(monitors: &[Monitor]) -> &Monitor {
    match std::env::args().nth(1) {
        Some(index) => {
            let index: usize = index
                .parse()
                .unwrap_or_else(|_| fail("用法: speaker [显示器序号]"));
            monitors
                .get(index)
                .unwrap_or_else(|| fail(&format!("没有序号为 {index} 的显示器")))
        }
        None => match monitors.iter().find(|monitor| !monitor.primary) {
            Some(monitor) => monitor,
            // 只有一块屏时问一句：程序没有控制台，双击运行不弹窗的话用户只会看到“没反应”。
            None if message_box(
                "没有检测到扩展屏（投影仪）。\n\n要改为镜像主屏吗？\n\n\
                 （演讲时请先把投影仪设为“扩展”模式再启动）",
                MB_YESNO | MB_ICONQUESTION,
            ) == IDYES.0 =>
            {
                monitors
                    .iter()
                    .find(|monitor| monitor.primary)
                    .unwrap_or(&monitors[0])
            }
            None => std::process::exit(0),
        },
    }
}

/// 弹一个系统消息框：GUI 程序没有控制台，出错提示只能靠它让用户看到。
fn message_box(text: &str, style: MESSAGEBOX_STYLE) -> i32 {
    let text: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    unsafe {
        MessageBoxW(
            HWND(0),
            PCWSTR(text.as_ptr()),
            w!("Speaker"),
            style | MB_TOPMOST,
        )
        .0
    }
}

fn create_window(target: &Monitor, primary: &Monitor, title_base: &str) -> Result<HWND> {
    let (width, height) = target.size();
    // 窗口开在主屏上，按目标屏幕的宽高比缩放到主屏可用区域的 80%。
    let area_width = (primary.rect.right - primary.rect.left) as f32 * 0.8;
    let area_height = (primary.rect.bottom - primary.rect.top) as f32 * 0.8;
    let scale = (area_width / width as f32)
        .min(area_height / height as f32)
        .min(1.0);
    let window_width = (width as f32 * scale) as i32;
    let window_height = (height as f32 * scale) as i32;
    let x = primary.rect.left + ((primary.rect.right - primary.rect.left) - window_width) / 2;
    let y = primary.rect.top + ((primary.rect.bottom - primary.rect.top) - window_height) / 2;

    let class: Vec<u16> = "SpeakerMirror".encode_utf16().chain(Some(0)).collect();
    let title: Vec<u16> = title_base.encode_utf16().chain(Some(0)).collect();

    unsafe {
        let hinstance: HINSTANCE = GetModuleHandleW(None)?.into();
        let class_info = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: icon_or_default(64)?,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hbrBackground: std::mem::zeroed(),
            lpszMenuName: PCWSTR::null(),
            lpszClassName: PCWSTR(class.as_ptr()),
            hIconSm: icon_or_default(32)?,
        };
        RegisterClassExW(&class_info);

        let hwnd = CreateWindowExW(
            // 默认置顶：镜像窗口要一直压在别的窗口上面，按 F9 可以取消。
            WS_EX_TOPMOST,
            PCWSTR(class.as_ptr()),
            PCWSTR(title.as_ptr()),
            // 无边框窗口：没有系统标题栏，拖动和缩放都由工具条与 WM_NCHITTEST 自己处理。
            WS_POPUP,
            x,
            y,
            window_width,
            window_height,
            HWND(0),
            HMENU(0),
            hinstance,
            None,
        );
        if hwnd.0 == 0 {
            return Err(windows::core::Error::from_win32());
        }

        // 窗口本身不参与采集：镜像画面里不会出现自己，该区域显示的是窗口后面的内容。
        // 需要 Windows 10 2004 及以上，老系统上调用会失败但不影响镜像。
        if let Err(error) = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) {
            println!("提示: 无法把窗口排除在采集之外（需要 Windows 10 2004 及以上）：{error}");
        }

        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);
        Ok(hwnd)
    }
}

/// 托盘图标所在的隐藏窗口：镜像窗口全部关掉以后它还在，程序才能继续留在托盘里。
fn create_tray_window() -> Result<HWND> {
    let class: Vec<u16> = "SpeakerTray".encode_utf16().chain(Some(0)).collect();
    let title: Vec<u16> = "Speaker 托盘".encode_utf16().chain(Some(0)).collect();

    unsafe {
        let hinstance: HINSTANCE = GetModuleHandleW(None)?.into();
        let class_info = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: WNDCLASS_STYLES(0),
            lpfnWndProc: Some(tray_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: HICON(0),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hbrBackground: std::mem::zeroed(),
            lpszMenuName: PCWSTR::null(),
            lpszClassName: PCWSTR(class.as_ptr()),
            hIconSm: HICON(0),
        };
        RegisterClassExW(&class_info);

        // 样式里没有 WS_VISIBLE，也不调用 ShowWindow：窗口只在后台收托盘消息。
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(class.as_ptr()),
            PCWSTR(title.as_ptr()),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            HWND(0),
            HMENU(0),
            hinstance,
            None,
        );
        if hwnd.0 == 0 {
            return Err(windows::core::Error::from_win32());
        }
        Ok(hwnd)
    }
}

unsafe extern "system" fn tray_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_TRAY => {
                let event = lparam.0 as u32;
                if event == WM_RBUTTONUP {
                    show_tray_menu(hwnd);
                } else if event == WM_LBUTTONDBLCLK {
                    open_new_window();
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                remove_tray_icon(hwnd);
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

/// 在光标处弹出菜单并返回命令号（0 表示取消）；build 负责往菜单里添项。
fn popup_menu(hwnd: HWND, build: impl FnOnce(HMENU)) -> usize {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return 0;
        };
        build(menu);
        let mut point = POINT { x: 0, y: 0 };
        let _ = GetCursorPos(&mut point);
        // 先把窗口提到前台，菜单才能在点别处时正常关闭。
        SetForegroundWindow(hwnd);
        let command = TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
            point.x,
            point.y,
            0,
            hwnd,
            None,
        );
        let _ = DestroyMenu(menu);
        command.0 as usize
    }
}

/// 托盘图标右键菜单：新建镜像窗口，或者退出整个程序。
fn show_tray_menu(hwnd: HWND) {
    let command = popup_menu(hwnd, |menu| unsafe {
        let _ = AppendMenuW(menu, MF_STRING, CMD_NEW_WINDOW, w!("新建镜像窗口"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, CMD_QUIT, w!("退出程序"));
    });

    match command {
        CMD_NEW_WINDOW => open_new_window(),
        CMD_QUIT => quit_app(hwnd),
        _ => {}
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            // 最小化时窗口看不见：停掉采集，还原时重建，避免在后台继续拷贝和重绘。
            WM_SIZE => {
                let minimized = wparam.0 == SIZE_MINIMIZED as usize;
                let need_resume = with_window(hwnd, |app| {
                    if minimized {
                        app.stop_capture();
                        false
                    } else {
                        if let Err(error) = app.renderer.resize() {
                            eprintln!("调整渲染目标失败: {error}");
                        }
                        app.redraw();
                        app.capture.is_none()
                    }
                })
                .unwrap_or(false);
                if need_resume {
                    // 重建采集要发同步 COM 调用，不能在这里做：这条 WM_SIZE 可能来自别人的 SendMessage。
                    let _ = PostMessageW(hwnd, WM_RESUME_CAPTURE, WPARAM(0), LPARAM(0));
                }
                LRESULT(0)
            }
            WM_RESUME_CAPTURE => {
                with_window(hwnd, |app| app.resume_capture());
                LRESULT(0)
            }
            WM_FRAME_ARRIVED => {
                let handled = with_window(hwnd, |app| {
                    if let Err(error) = app.on_frame() {
                        eprintln!("取帧失败: {error}");
                    }
                });
                if handled.is_none() {
                    mark_pending_frame(hwnd);
                }
                LRESULT(0)
            }
            // 快捷键只用功能键：字母键会被输入法截走，焦点在窗口上时也收不到。
            // F10 和 Alt 一样属于系统键，Windows 发的是 WM_SYSKEYDOWN，两种消息都要处理。
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let key = VIRTUAL_KEY(wparam.0 as u16);
                if key == VK_ESCAPE {
                    with_window(hwnd, |app| {
                        if app.ui.fullscreen {
                            report(app.set_fullscreen(false));
                        }
                    });
                } else if let Some(tool) = Tool::from_key(key) {
                    with_window(hwnd, |app| app.activate(tool));
                } else {
                    return DefWindowProcW(hwnd, msg, wparam, lparam);
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let (x, y) = lparam_point(lparam);
                with_window(hwnd, |app| app.on_mouse_move(x, y));
                LRESULT(0)
            }
            // 工具条空白处和缩放边框在命中测试里算非客户区，光标在那上面时系统只发这条消息。
            WM_NCMOUSEMOVE => {
                let (screen_x, screen_y) = lparam_point(lparam);
                with_window(hwnd, |app| {
                    let mut rect: RECT = std::mem::zeroed();
                    if GetWindowRect(hwnd, &mut rect).is_ok() {
                        app.on_mouse_move(screen_x - rect.left, screen_y - rect.top);
                    }
                });
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let (x, y) = lparam_point(lparam);
                with_window(hwnd, |app| app.on_left_down(x, y));
                LRESULT(0)
            }
            WM_LBUTTONDBLCLK | WM_NCLBUTTONDBLCLK => {
                with_window(hwnd, |app| report(app.set_fullscreen(!app.ui.fullscreen)));
                LRESULT(0)
            }
            WM_NCHITTEST => {
                let (x, y) = lparam_point(lparam);
                with_window(hwnd, |app| app.hit_test(x, y)).unwrap_or(LRESULT(HTCLIENT as isize))
            }
            WM_TIMER => {
                with_window(hwnd, |app| app.on_timer(wparam.0));
                LRESULT(0)
            }
            // 只收掉这个窗口：程序继续留在托盘里，新窗口从托盘图标再开。
            WM_DESTROY => {
                // 窗口销毁时 App 会跟着释放，先按顺序停掉采集，避免 WinRT 在退出时终止进程。
                with_window(hwnd, |app| app.stop_capture());
                close_window(hwnd);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

/// 从 lparam 里取出坐标：低 16 位是 x，高 16 位是 y，都是有符号的。
fn lparam_point(lparam: LPARAM) -> (i32, i32) {
    let x = (lparam.0 & 0xFFFF) as i16 as i32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    (x, y)
}

fn report(result: Result<()>) {
    if let Err(error) = result {
        eprintln!("操作失败: {error}");
    }
}

/// 优先用代码画的图标，画不出来时退回系统默认图标。
fn icon_or_default(size: i32) -> Result<HICON> {
    let icon = make_icon(size);
    if icon.0 != 0 {
        return Ok(icon);
    }
    unsafe { LoadIconW(None, IDI_APPLICATION) }
}

/// 程序图标：像素来自 icon_art（和 exe 资源里的图标同源），这里把它包成 HICON。
/// 画不出来时返回空句柄。
fn make_icon(size: i32) -> HICON {
    let bgra = icon_art::render(size as u32);
    let row = size as usize;
    // 1 位遮罩：完全透明的像素置 1，其余为 0；DIB 的行按 32 位对齐。
    let stride = (row + 31) / 32 * 4;
    let mut mask = vec![0u8; stride * row];
    for y in 0..row {
        for x in 0..row {
            if bgra[(y * row + x) * 4 + 3] == 0 {
                mask[y * stride + x / 8] |= 0x80 >> (x % 8);
            }
        }
    }

    unsafe {
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(screen);
        let icon = match (
            create_dib(dc, size, 32, &bgra),
            create_dib(dc, size, 1, &mask),
        ) {
            (Some(color), Some(mask_bitmap)) => {
                let icon = CreateIconIndirect(&ICONINFO {
                    fIcon: BOOL(1),
                    xHotspot: 0,
                    yHotspot: 0,
                    hbmMask: mask_bitmap,
                    hbmColor: color,
                })
                .unwrap_or(HICON(0));
                let _ = DeleteObject(mask_bitmap);
                let _ = DeleteObject(color);
                icon
            }
            _ => HICON(0),
        };
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        icon
    }
}

/// 建一块自上而下的 DIB 并把像素拷进去（biHeight 取负数表示行序和屏幕一致）。
fn create_dib(dc: HDC, size: i32, bit_count: u16, bits: &[u8]) -> Option<HBITMAP> {
    unsafe {
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = size;
        info.bmiHeader.biHeight = -size;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = bit_count;
        info.bmiHeader.biCompression = BI_RGB.0;

        let mut pointer: *mut c_void = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut pointer, None, 0).ok()?;
        std::ptr::copy_nonoverlapping(bits.as_ptr(), pointer as *mut u8, bits.len());
        Some(bitmap)
    }
}

fn add_tray_icon(hwnd: HWND) {
    let Ok(icon) = icon_or_default(32) else {
        return;
    };
    let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = hwnd;
    data.uID = TRAY_ID;
    data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    data.uCallbackMessage = WM_TRAY;
    data.hIcon = icon;
    let tip: Vec<u16> = "Speaker 镜像（右键菜单，双击新建窗口）".encode_utf16().collect();
    let len = tip.len().min(data.szTip.len() - 1);
    data.szTip[..len].copy_from_slice(&tip[..len]);
    unsafe {
        Shell_NotifyIconW(NIM_ADD, &data);
    }
}

fn remove_tray_icon(hwnd: HWND) {
    let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = hwnd;
    data.uID = TRAY_ID;
    unsafe {
        Shell_NotifyIconW(NIM_DELETE, &data);
    }
}

/// 取出指定窗口的 App 再执行，避免绘制过程中重入消息处理时借用冲突。
/// 执行期间这个 App 不在列表里，重入时找不到它，返回 None。
fn with_window<R>(hwnd: HWND, f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APPS.with(|cell| {
        let mut app = {
            let mut apps = cell.borrow_mut();
            let index = apps.iter().position(|app| app.renderer.hwnd == hwnd)?;
            apps.swap_remove(index)
        };
        let result = f(&mut app);
        let mut apps = cell.borrow_mut();
        // 执行期间窗口可能已经被销毁（例如菜单里点了退出），这时 App 随窗口一起释放。
        if unsafe { IsWindow(hwnd) }.as_bool() {
            apps.push(app);
        }
        Some(result)
    })
    .inspect(|_| replay_pending_frame(hwnd))
}

/// 记下一条因为 App 被借用而没处理成的帧通知。
fn mark_pending_frame(hwnd: HWND) {
    if !unsafe { IsWindow(hwnd) }.as_bool() {
        return;
    }
    PENDING_FRAMES.with(|cell| {
        let mut pending = cell.borrow_mut();
        if !pending.contains(&hwnd) {
            pending.push(hwnd);
        }
    });
}

/// App 归还之后再补发一次帧通知，让被菜单/拖动挡掉的帧有机会被取走。
fn replay_pending_frame(hwnd: HWND) {
    let pending = PENDING_FRAMES.with(|cell| {
        let mut pending = cell.borrow_mut();
        pending.iter().position(|item| *item == hwnd).map(|index| pending.swap_remove(index))
    });
    if pending.is_some() && unsafe { IsWindow(hwnd) }.as_bool() {
        unsafe {
            let _ = PostMessageW(hwnd, WM_FRAME_ARRIVED, WPARAM(0), LPARAM(0));
        }
    }
}

/// 窗口销毁时把它的 App 从列表里拿掉，渲染器和采集会话随之释放。
fn close_window(hwnd: HWND) {
    let app = APPS.with(|cell| {
        let mut apps = cell.borrow_mut();
        let index = apps.iter().position(|app| app.renderer.hwnd == hwnd)?;
        Some(apps.swap_remove(index))
    });
    drop(app);
}

/// 当前还开着的镜像窗口。
fn window_hwnds() -> Vec<HWND> {
    APPS.with(|cell| cell.borrow().iter().map(|app| app.renderer.hwnd).collect())
}

struct App {
    renderer: Renderer,
    /// 最小化时为 None：采集会话整体释放，后台不再产生帧。
    capture: Option<Capture>,
    /// 最新的一帧。持有它既是告诉帧池这块缓冲还在用，也让重绘始终有内容可画。
    frame: Option<Direct3D11CaptureFrame>,
    /// 当前正在镜像的显示器。
    monitor: Monitor,
    borderless: bool,
    title: String,
    ui: UiState,
    /// 进入全屏前的窗口位置，退出时原样还原。
    restore_rect: RECT,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    Fullscreen,
    Topmost,
    Cursor,
    Monitor,
    Minimize,
    Close,
}

const TOOLS: [Tool; 6] = [
    Tool::Fullscreen,
    Tool::Topmost,
    Tool::Cursor,
    Tool::Monitor,
    Tool::Minimize,
    Tool::Close,
];

impl Tool {
    fn label(self) -> &'static str {
        match self {
            Tool::Fullscreen => "全屏 F11",
            Tool::Topmost => "置顶 F9",
            Tool::Cursor => "光标 F10",
            Tool::Monitor => "显示器",
            Tool::Minimize => "最小化",
            Tool::Close => "关闭窗口",
        }
    }

    /// 快捷键到工具的映射：字母键会被输入法截走，所以只用功能键。
    fn from_key(key: VIRTUAL_KEY) -> Option<Tool> {
        match key {
            VK_F11 => Some(Tool::Fullscreen),
            VK_F9 => Some(Tool::Topmost),
            VK_F10 => Some(Tool::Cursor),
            _ => None,
        }
    }

    fn is_on(self, ui: &UiState) -> bool {
        match self {
            Tool::Fullscreen => ui.fullscreen,
            Tool::Topmost => ui.topmost,
            Tool::Cursor => ui.cursor,
            Tool::Monitor | Tool::Minimize | Tool::Close => false,
        }
    }
}

/// 界面状态：工具条是否显示、鼠标悬停在哪个按钮上，以及三个开关。
#[derive(Clone, Copy)]
struct UiState {
    toolbar: bool,
    hover: Option<Tool>,
    fullscreen: bool,
    topmost: bool,
    cursor: bool,
}

/// 工具条上某个按钮的矩形。按钮靠右排列，最后一个在最右边。
fn tool_rect(width: f32, tool: Tool) -> D2D_RECT_F {
    let index = TOOLS.iter().position(|item| *item == tool).unwrap_or(0) as f32;
    let right = width - TOOL_MARGIN - (TOOLS.len() as f32 - 1.0 - index) * (TOOL_WIDTH + TOOL_GAP);
    let top = (TOOLBAR_HEIGHT - TOOL_HEIGHT) / 2.0;
    D2D_RECT_F {
        left: right - TOOL_WIDTH,
        top,
        right,
        bottom: top + TOOL_HEIGHT,
    }
}

/// 客户区坐标落在哪个按钮上。
fn tool_at(width: f32, x: f32, y: f32) -> Option<Tool> {
    if y < 0.0 || y >= TOOLBAR_HEIGHT {
        return None;
    }
    TOOLS.iter().copied().find(|tool| {
        let rect = tool_rect(width, *tool);
        x >= rect.left && x < rect.right && y >= rect.top && y < rect.bottom
    })
}

impl App {
    /// 按 帧 → 会话 → 帧池 的顺序放掉采集资源：顺序不对或漏掉 Close 会让 WinRT 直接终止进程。
    fn stop_capture(&mut self) {
        self.renderer.clear_frame();
        if let Some(frame) = self.frame.take() {
            let _ = frame.Close();
        }
        if let Some(capture) = self.capture.take() {
            let _ = capture.session.Close();
            let _ = capture.pool.Close();
        }
    }

    /// 窗口还原：重新接上采集会话，并按当前开关状态校正光标采集。
    fn resume_capture(&mut self) {
        if self.capture.is_some() {
            return;
        }
        match attach_capture(self.renderer.hwnd, &self.renderer, &self.monitor, self.borderless) {
            Ok(capture) => {
                let _ = capture.session.SetIsCursorCaptureEnabled(self.ui.cursor);
                self.capture = Some(capture);
            }
            Err(error) => eprintln!("恢复采集失败: {error}"),
        }
    }

    fn on_frame(&mut self) -> Result<()> {
        let Some(capture) = self.capture.as_ref() else {
            return Ok(());
        };
        // 界面线程落后时帧会积压：只留最新的一帧，其余直接关闭，避免显示过时画面。
        let mut latest: Option<Direct3D11CaptureFrame> = None;
        while let Ok(frame) = capture.pool.TryGetNextFrame() {
            if let Some(stale) = latest.replace(frame) {
                stale.Close()?;
            }
        }
        let Some(frame) = latest else {
            return Ok(());
        };

        // 取表面失败时也要把这帧关掉：WinRT 的帧不还回去，帧池的缓冲会被它一直占着，
        // 攒满两个缓冲之后 FrameArrived 就再也不会来了，画面会永久停住。
        let surface = (|| -> Result<(ID3D11Texture2D, D3D11_TEXTURE2D_DESC)> {
            let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
            let source: ID3D11Texture2D = unsafe { access.GetInterface() }?;
            let mut desc: D3D11_TEXTURE2D_DESC = unsafe { std::mem::zeroed() };
            unsafe { source.GetDesc(&mut desc) };
            Ok((source, desc))
        })();
        let (source, desc) = match surface {
            Ok(surface) => surface,
            Err(error) => {
                let _ = frame.Close();
                return Err(error);
            }
        };

        // 直接画采集纹理，不再整帧拷一份：拷贝每帧要搬一整屏像素，是本程序最大的 GPU 开销。
        // 代价是必须一直持有这一帧（帧池才知道这块缓冲还在用），下一帧到达时再关掉旧的。
        let wrapped = self.renderer.wrap_frame(&source, &desc);
        if let Some(previous) = self.frame.replace(frame) {
            previous.Close()?;
        }
        wrapped?;
        self.redraw();
        Ok(())
    }

    fn redraw(&mut self) {
        if let Err(error) = self.renderer.draw(&self.ui, &self.title) {
            eprintln!("重绘失败: {error}");
        }
    }

    fn client_width(&self) -> f32 {
        let mut client: RECT = unsafe { std::mem::zeroed() };
        if unsafe { GetClientRect(self.renderer.hwnd, &mut client) }.is_err() {
            return 0.0;
        }
        (client.right - client.left) as f32
    }

    fn set_ui(&mut self, toolbar: bool, hover: Option<Tool>) {
        if self.ui.toolbar == toolbar && self.ui.hover == hover {
            return;
        }
        self.ui.toolbar = toolbar;
        self.ui.hover = hover;
        let hwnd = self.renderer.hwnd;
        unsafe {
            if toolbar {
                SetTimer(hwnd, TOOLBAR_TIMER, TOOLBAR_POLL_MS, None);
            } else {
                let _ = KillTimer(hwnd, TOOLBAR_TIMER);
            }
        }
        self.redraw();
    }

    fn on_mouse_move(&mut self, x: i32, y: i32) {
        let hover = tool_at(self.client_width(), x as f32, y as f32);
        self.set_ui((y as f32) < TOOLBAR_TRIGGER, hover);
    }

    /// 光标相对窗口左上角的坐标；光标不在窗口里时返回 None。
    fn cursor_in_window(&self) -> Option<(i32, i32)> {
        let mut point = POINT { x: 0, y: 0 };
        let mut rect: RECT = unsafe { std::mem::zeroed() };
        unsafe {
            GetCursorPos(&mut point).ok()?;
            GetWindowRect(self.renderer.hwnd, &mut rect).ok()?;
        }
        if point.x < rect.left || point.x >= rect.right || point.y < rect.top || point.y >= rect.bottom
        {
            return None;
        }
        Some((point.x - rect.left, point.y - rect.top))
    }

    fn on_timer(&mut self, id: usize) {
        if id == HINT_TIMER {
            let _ = unsafe { KillTimer(self.renderer.hwnd, HINT_TIMER) };
            self.set_ui(false, None);
            return;
        }
        if id != TOOLBAR_TIMER || !self.ui.toolbar {
            return;
        }
        // 工具条空白处在命中测试里算“标题栏”，光标移到上面时系统只发非客户区消息；
        // 光标从那里直接离开窗口也不会有任何消息。所以收起工具条统一靠这里定时判断。
        let keep = matches!(self.cursor_in_window(), Some((_, y)) if (y as f32) < TOOLBAR_TRIGGER);
        if !keep {
            self.set_ui(false, None);
        }
    }

    /// 工具条按钮与快捷键共用的动作。
    fn activate(&mut self, tool: Tool) {
        match tool {
            Tool::Fullscreen => report(self.set_fullscreen(!self.ui.fullscreen)),
            Tool::Topmost => self.set_topmost(!self.ui.topmost),
            Tool::Cursor => self.set_cursor(!self.ui.cursor),
            Tool::Monitor => self.show_monitor_menu(),
            Tool::Minimize => unsafe {
                ShowWindow(self.renderer.hwnd, SW_MINIMIZE);
            },
            // 只关这个窗口：程序继续留在托盘里，新窗口从托盘图标再开。
            Tool::Close => unsafe {
                let _ = PostMessageW(self.renderer.hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
            },
        }
    }

    fn on_left_down(&mut self, x: i32, y: i32) {
        if !self.ui.toolbar {
            return;
        }
        if let Some(tool) = tool_at(self.client_width(), x as f32, y as f32) {
            self.activate(tool);
        }
    }

    /// 窗口没有系统边框，缩放和拖动都要自己判断。
    fn hit_test(&self, screen_x: i32, screen_y: i32) -> LRESULT {
        let hwnd = self.renderer.hwnd;
        let mut rect: RECT = unsafe { std::mem::zeroed() };
        if unsafe { GetWindowRect(hwnd, &mut rect) }.is_err() {
            return LRESULT(HTCLIENT as isize);
        }
        if !self.ui.fullscreen {
            let border =
                unsafe { GetSystemMetrics(SM_CXSIZEFRAME) + GetSystemMetrics(SM_CXPADDEDBORDER) };
            let left = screen_x < rect.left + border;
            let right = screen_x >= rect.right - border;
            let top = screen_y < rect.top + border;
            let bottom = screen_y >= rect.bottom - border;
            let code = match (left, right, top, bottom) {
                (true, _, true, _) => HTTOPLEFT,
                (_, true, true, _) => HTTOPRIGHT,
                (true, _, _, true) => HTBOTTOMLEFT,
                (_, true, _, true) => HTBOTTOMRIGHT,
                (true, _, _, _) => HTLEFT,
                (_, true, _, _) => HTRIGHT,
                (_, _, true, _) => HTTOP,
                (_, _, _, true) => HTBOTTOM,
                _ => 0,
            };
            if code != 0 {
                return LRESULT(code as isize);
            }
        }
        // 工具条上没点中按钮的地方当作标题栏，可以拖动窗口。
        if self.ui.toolbar {
            let width = (rect.right - rect.left) as f32;
            let x = (screen_x - rect.left) as f32;
            let y = (screen_y - rect.top) as f32;
            if tool_at(width, x, y).is_none() && y >= 0.0 && y < TOOLBAR_HEIGHT {
                return LRESULT(HTCAPTION as isize);
            }
        }
        LRESULT(HTCLIENT as isize)
    }

    fn set_topmost(&mut self, enable: bool) {
        if self.ui.fullscreen {
            println!("全屏时窗口固定置顶，退出全屏后再切换");
            return;
        }
        let after = if enable { HWND_TOPMOST } else { HWND_NOTOPMOST };
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        if let Err(error) = unsafe { SetWindowPos(self.renderer.hwnd, after, 0, 0, 0, 0, flags) } {
            eprintln!("切换置顶失败: {error}");
            return;
        }
        self.ui.topmost = enable;
        self.redraw();
    }

    fn set_cursor(&mut self, enable: bool) {
        // 最小化时没有采集会话，只记下状态，还原时由 resume_capture 应用。
        if let Some(capture) = self.capture.as_ref()
            && let Err(error) = capture.session.SetIsCursorCaptureEnabled(enable)
        {
            eprintln!("切换光标采集失败: {error}");
            return;
        }
        self.ui.cursor = enable;
        self.redraw();
    }

    /// 点击"显示器"按钮弹出菜单，列出所有显示器，选中后切换当前窗口的镜像目标。
    fn show_monitor_menu(&mut self) {
        let hwnd = self.renderer.hwnd;
        let current = self.monitor.handle;

        // 命令号 = 序号 + 1，0 留给"取消"。
        let command = popup_menu(hwnd, |menu| {
            MONITORS.with(|cell| {
                for (index, monitor) in cell.borrow().iter().enumerate() {
                    let (width, height) = monitor.size();
                    let role = if monitor.primary { "主屏" } else { "扩展屏" };
                    let text = HSTRING::from(format!(
                        "[{index}] {} {width}x{height}（{role}）",
                        monitor.device
                    ));
                    let flags = if monitor.handle == current {
                        MF_STRING | MF_CHECKED
                    } else {
                        MF_STRING
                    };
                    unsafe {
                        let _ = AppendMenuW(menu, flags, index + 1, &text);
                    }
                }
            });
        });

        let target = command
            .checked_sub(1)
            .and_then(|index| MONITORS.with(|cell| cell.borrow().get(index).cloned()));
        if let Some(target) = target {
            self.switch_monitor(&target);
        }
    }

    /// 把当前窗口的镜像目标切到另一块显示器。
    fn switch_monitor(&mut self, monitor: &Monitor) {
        if monitor.handle == self.monitor.handle {
            return;
        }
        match attach_capture(self.renderer.hwnd, &self.renderer, monitor, self.borderless) {
            Ok(capture) => {
                // 新会话默认开光标，这里按当前开关状态校正一次。
                let _ = capture.session.SetIsCursorCaptureEnabled(self.ui.cursor);
                self.stop_capture();
                self.capture = Some(capture);
                self.monitor = monitor.clone();
                self.title = monitor.title();
                if let Err(error) = self.renderer.resize() {
                    eprintln!("调整渲染目标失败: {error}");
                }
                self.redraw();
            }
            Err(error) => eprintln!("切换显示器失败: {error}"),
        }
    }

    /// 切换全屏：铺满窗口当前所在的屏幕，并保持置顶。
    fn set_fullscreen(&mut self, enable: bool) -> Result<()> {
        let hwnd = self.renderer.hwnd;
        unsafe {
            if enable {
                let mut rect: RECT = std::mem::zeroed();
                GetWindowRect(hwnd, &mut rect)?;
                let mut info: MONITORINFO = std::mem::zeroed();
                info.cbSize = size_of::<MONITORINFO>() as u32;
                let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                if !GetMonitorInfoW(monitor, &mut info).as_bool() {
                    return Err(windows::core::Error::from_win32());
                }
                // 确认目标屏幕可用之后再动窗口，避免失败时留下错误的窗口位置。
                self.restore_rect = rect;
                let area = info.rcMonitor;
                SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    area.left,
                    area.top,
                    area.right - area.left,
                    area.bottom - area.top,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                )?;
            } else {
                let rect = self.restore_rect;
                let after = if self.ui.topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
                SetWindowPos(
                    hwnd,
                    after,
                    rect.left,
                    rect.top,
                    rect.right - rect.left,
                    rect.bottom - rect.top,
                    SWP_NOACTIVATE,
                )?;
            }
        }
        self.ui.fullscreen = enable;

        // 移动窗口会同步触发 WM_SIZE，但那时 App 已被取出、消息里的重绘不会执行，这里自己重设一次。
        self.renderer.resize()?;
        self.redraw();
        Ok(())
    }
}

struct Renderer {
    hwnd: HWND,
    winrt_device: IDirect3DDevice,
    d2d: ID2D1DeviceContext,
    swap_chain: IDXGISwapChain1,
    _target: Option<ID2D1Bitmap1>,
    frame_texture: Option<ID3D11Texture2D>,
    frame_bitmap: Option<ID2D1Bitmap1>,
    frame_size: (u32, u32),
    dwrite: IDWriteFactory,
    text_format: IDWriteTextFormat,
    /// 6 个按钮的文本 layout，只建一次：每帧重新排版会明显吃 CPU。
    tool_layouts: Vec<IDWriteTextLayout>,
    /// 标题 layout 按（文字, 可用宽度）缓存，窗口大小不变时不用重排。
    title: String,
    title_width: f32,
    title_layout: Option<IDWriteTextLayout>,
    brush: ID2D1SolidColorBrush,
}

impl Renderer {
    fn new(hwnd: HWND) -> Result<Self> {
        unsafe {
            let mut d3d = None;
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                None,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&[D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&mut d3d),
                None,
                None,
            )?;
            let d3d = d3d.unwrap();

            let dxgi_device: IDXGIDevice = d3d.cast()?;
            let factory: IDXGIFactory2 = dxgi_device.GetAdapter()?.GetParent()?;
            let device: IUnknown = d3d.cast()?;
            let swap_chain_desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: 0,
                Height: 0,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                Stereo: BOOL(0),
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_NONE,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                AlphaMode: DXGI_ALPHA_MODE_IGNORE,
                Flags: 0,
            };
            let swap_chain =
                factory.CreateSwapChainForHwnd(&device, hwnd, &swap_chain_desc, None, None)?;

            let d2d_factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d2d = d2d_factory
                .CreateDevice(&dxgi_device)?
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            // 按物理像素绘制，窗口缩放与 DPI 交给坐标换算处理。
            d2d.SetDpi(96.0, 96.0);

            // 工具条上的文字用 DirectWrite 画。
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let text_format = dwrite.CreateTextFormat(
                w!("Microsoft YaHei UI"),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                15.0,
                w!("zh-cn"),
            )?;
            text_format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            // 按钮文字固定，一次性排好版；每帧重新 DrawText 会反复做文本排版。
            let mut tool_layouts = Vec::with_capacity(TOOLS.len());
            for tool in TOOLS {
                let text: Vec<u16> = tool.label().encode_utf16().collect();
                let layout =
                    dwrite.CreateTextLayout(&text, &text_format, TOOL_WIDTH, TOOL_HEIGHT)?;
                layout.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
                layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                tool_layouts.push(layout);
            }
            let brush = d2d.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 1.0,
                },
                None,
            )?;

            let winrt_device: IDirect3DDevice =
                CreateDirect3D11DeviceFromDXGIDevice(&dxgi_device)?.cast()?;

            let mut renderer = Self {
                hwnd,
                winrt_device,
                d2d,
                swap_chain,
                _target: None,
                frame_texture: None,
                frame_bitmap: None,
                frame_size: (0, 0),
                dwrite,
                text_format,
                tool_layouts,
                title: String::new(),
                title_width: 0.0,
                title_layout: None,
                brush,
            };
            renderer.resize()?;
            Ok(renderer)
        }
    }

    fn resize(&mut self) -> Result<()> {
        unsafe {
            self.d2d.SetTarget(None);
            self._target = None;
            self.swap_chain
                .ResizeBuffers(0, 0, 0, DXGI_FORMAT_UNKNOWN, 0)?;

            let surface: IDXGISurface = self.swap_chain.GetBuffer(0)?;
            let bitmap = self.d2d.CreateBitmapFromDxgiSurface(
                &surface,
                Some(&D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_IGNORE,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                    colorContext: ManuallyDrop::new(None),
                }),
            )?;
            let image: ID2D1Image = bitmap.cast()?;
            self.d2d.SetTarget(Some(&image));
            self._target = Some(bitmap);
            Ok(())
        }
    }

    /// 让 D2D 直接引用这一帧的纹理。帧池会轮换缓冲，纹理换了（或尺寸变了）才重建位图。
    fn wrap_frame(&mut self, source: &ID3D11Texture2D, desc: &D3D11_TEXTURE2D_DESC) -> Result<()> {
        let same_texture = self
            .frame_texture
            .as_ref()
            .is_some_and(|texture| texture.as_raw() == source.as_raw());
        if same_texture && self.frame_size == (desc.Width, desc.Height) {
            return Ok(());
        }

        let surface: IDXGISurface = source.cast()?;
        let bitmap = unsafe {
            self.d2d.CreateBitmapFromDxgiSurface(
                &surface,
                Some(&D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: desc.Format,
                        alphaMode: D2D1_ALPHA_MODE_IGNORE,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
                    colorContext: ManuallyDrop::new(None),
                }),
            )
        }?;
        self.frame_bitmap = Some(bitmap);
        self.frame_texture = Some(source.clone());
        self.frame_size = (desc.Width, desc.Height);
        Ok(())
    }

    /// 丢掉对最后一帧纹理的引用（最小化、切换显示器时）。
    fn clear_frame(&mut self) {
        self.frame_bitmap = None;
        self.frame_texture = None;
        self.frame_size = (0, 0);
    }

    fn draw(&mut self, ui: &UiState, title: &str) -> Result<()> {
        let mut client: RECT = unsafe { std::mem::zeroed() };
        unsafe { GetClientRect(self.hwnd, &mut client)? };
        let width = (client.right - client.left) as f32;
        let height = (client.bottom - client.top) as f32;
        if width <= 0.0 || height <= 0.0 {
            return Ok(());
        }

        unsafe {
            self.d2d.BeginDraw();
            self.d2d.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            }));

            if let Some(bitmap) = self.frame_bitmap.as_ref() {
                let size = bitmap.GetSize();
                // 等比缩放到整个客户区并居中，四周留黑边：窗口怎么缩放都完整显示整块被镜像的屏幕。
                let scale = (width / size.width).min(height / size.height);
                let left = (width - size.width * scale) / 2.0;
                let top = (height - size.height * scale) / 2.0;
                let destination = D2D_RECT_F {
                    left,
                    top,
                    right: left + size.width * scale,
                    bottom: top + size.height * scale,
                };
                let source = D2D_RECT_F {
                    left: 0.0,
                    top: 0.0,
                    right: size.width,
                    bottom: size.height,
                };
                let frame: ID2D1Bitmap = bitmap.cast()?;
                // DrawBitmap 有明确的目标矩形，才能真正按窗口大小缩放；DrawImage 只能按原尺寸 1:1 绘制。
                self.d2d.DrawBitmap(
                    &frame,
                    Some(&destination),
                    1.0,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    Some(&source),
                );
            }

            if ui.toolbar {
                self.draw_toolbar(ui, title, width);
            }

            // 橙色外框画在镜像和工具条之上，贴着窗口四条边。
            self.set_color(BORDER_COLOR.0, BORDER_COLOR.1, BORDER_COLOR.2, 1.0);
            let edges = [
                D2D_RECT_F { left: 0.0, top: 0.0, right: width, bottom: BORDER_WIDTH },
                D2D_RECT_F { left: 0.0, top: height - BORDER_WIDTH, right: width, bottom: height },
                D2D_RECT_F { left: 0.0, top: 0.0, right: BORDER_WIDTH, bottom: height },
                D2D_RECT_F { left: width - BORDER_WIDTH, top: 0.0, right: width, bottom: height },
            ];
            for edge in &edges {
                self.d2d.FillRectangle(edge, &self.brush);
            }

            self.d2d.EndDraw(None, None)?;
            self.swap_chain.Present(1, 0).ok()?;
        }
        Ok(())
    }

    fn set_color(&self, r: f32, g: f32, b: f32, a: f32) {
        unsafe {
            self.brush.SetColor(&D2D1_COLOR_F { r, g, b, a });
        }
    }

    fn draw_toolbar(&mut self, ui: &UiState, title: &str, width: f32) {
        let bar = D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: width,
            bottom: TOOLBAR_HEIGHT,
        };
        self.set_color(0.09, 0.09, 0.11, 0.92);
        unsafe {
            self.d2d.FillRectangle(&bar, &self.brush);
        }

        // 标题文字靠左，右边留给按钮；只有文字或可用宽度变了才重新排版。
        let tools_width = TOOLS.len() as f32 * (TOOL_WIDTH + TOOL_GAP) + TOOL_MARGIN;
        let title_width = (width - tools_width - TOOL_MARGIN).max(0.0);
        if self.title != title || self.title_width != title_width {
            let text: Vec<u16> = title.encode_utf16().collect();
            self.title = title.to_owned();
            self.title_width = title_width;
            self.title_layout = unsafe {
                self.dwrite
                    .CreateTextLayout(&text, &self.text_format, title_width, TOOLBAR_HEIGHT)
                    .ok()
            };
            if let Some(layout) = self.title_layout.as_ref() {
                unsafe {
                    let _ = layout.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
                    let _ = layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                }
            }
        }

        unsafe {
            if let Some(layout) = self.title_layout.as_ref() {
                self.set_color(0.85, 0.85, 0.88, 1.0);
                self.d2d.DrawTextLayout(
                    D2D_POINT_2F { x: TOOL_MARGIN, y: 0.0 },
                    layout,
                    &self.brush,
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                );
            }

            for (tool, layout) in TOOLS.iter().zip(self.tool_layouts.iter()) {
                let rect = tool_rect(width, *tool);
                let (r, g, b) = match (tool.is_on(ui), ui.hover == Some(*tool)) {
                    (true, _) => (0.16, 0.42, 0.85),
                    (false, true) => (0.30, 0.30, 0.34),
                    (false, false) => (0.20, 0.20, 0.23),
                };
                self.set_color(r, g, b, 1.0);
                let rounded = D2D1_ROUNDED_RECT {
                    rect,
                    radiusX: 6.0,
                    radiusY: 6.0,
                };
                self.d2d.FillRoundedRectangle(&rounded, &self.brush);

                self.set_color(1.0, 1.0, 1.0, 1.0);
                self.d2d.DrawTextLayout(
                    D2D_POINT_2F { x: rect.left, y: rect.top },
                    layout,
                    &self.brush,
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                );
            }
        }
    }
}
