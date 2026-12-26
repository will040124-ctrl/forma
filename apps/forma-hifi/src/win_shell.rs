//! A hidden top-level window owns the tray icon, hotkeys and activation endpoint.
//! Its thread never touches GPUI. The HWND passed to GPUI is only a PostMessage target.

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use serde::{Deserialize, Serialize};
use std::{
    cell::{Cell, OnceCell, RefCell},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use windows::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_HOTKEY_ALREADY_REGISTERED, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT,
            POINT, WAIT_ABANDONED, WAIT_OBJECT_0, WPARAM,
        },
        System::{
            LibraryLoader::GetModuleHandleW,
            Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject},
        },
        UI::{
            Input::KeyboardAndMouse::{
                HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
                RegisterHotKey, UnregisterHotKey, VK_F1, VK_F12,
            },
            Shell::{
                NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
                Shell_NotifyIconW,
            },
            WindowsAndMessaging::*,
        },
    },
    core::{Error, HRESULT, PCWSTR, w},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum ShellAction {
    TogglePlayback,
    Previous,
    Next,
    VolumeUp,
    VolumeDown,
    ToggleFavorite,
    ToggleLyrics,
    ToggleMiniPlayer,
}

pub(crate) const HOTKEY_ALT: u16 = MOD_ALT.0 as u16;
pub(crate) const HOTKEY_CONTROL: u16 = MOD_CONTROL.0 as u16;
pub(crate) const HOTKEY_SHIFT: u16 = MOD_SHIFT.0 as u16;
pub(crate) const HOTKEY_WIN: u16 = MOD_WIN.0 as u16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct HotkeyBinding {
    pub(crate) action: ShellAction,
    pub(crate) modifiers: u16,
    pub(crate) key: u16,
}

pub(crate) fn default_hotkeys() -> Vec<HotkeyBinding> {
    use ShellAction::*;
    [
        TogglePlayback,
        Previous,
        Next,
        VolumeUp,
        VolumeDown,
        ToggleFavorite,
        ToggleLyrics,
        ToggleMiniPlayer,
    ]
    .into_iter()
    .enumerate()
    .map(|(i, action)| HotkeyBinding {
        action,
        modifiers: HOTKEY_ALT | HOTKEY_CONTROL | HOTKEY_SHIFT,
        key: VK_F1.0 + i as u16,
    })
    .collect()
}

#[derive(Clone, Debug)]
pub(crate) struct HotkeyFailure {
    pub(crate) binding: HotkeyBinding,
    pub(crate) reason: String,
}

#[derive(Debug)]
pub(crate) enum ShellEvent {
    ShowMain,
    HideMain,
    Action(ShellAction),
    Quit,
    TrayAvailability(bool),
    HotkeyResults(Vec<HotkeyFailure>),
}

pub(crate) enum WinShellStartup {
    Primary(WinShell),
    ActivatedExisting,
}

pub(crate) struct WinShell {
    hwnd: usize,
    commands: mpsc::Sender<Command>,
    events: Option<UnboundedReceiver<ShellEvent>>,
    tray: Arc<AtomicBool>,
    stopped: mpsc::Receiver<()>,
}

enum Command {
    Tray(bool),
    Hotkeys(Vec<HotkeyBinding>),
    Stop,
}

#[cfg(test)]
const CLASS: PCWSTR = w!("Forma.HiFi.Shell.IsolatedTest");
#[cfg(not(test))]
const CLASS: PCWSTR = w!("Forma.HiFi.Shell.61891528-F7B6-4FC8-918C-245F97E20451");
const WAKE: u32 = WM_APP + 1;
const COMMAND: u32 = WM_APP + 2;
const TRAY: u32 = WM_APP + 3;

impl WinShell {
    pub(crate) fn start(space_preview: bool) -> Result<WinShellStartup, String> {
        let (commands, rx) = mpsc::channel();
        let (tx, events) = unbounded_channel();
        let (ready, startup) = mpsc::sync_channel(0);
        let (done, stopped) = mpsc::channel();
        let tray = Arc::new(AtomicBool::new(false));
        let available = tray.clone();
        thread::Builder::new()
            .name("forma-shell".into())
            .spawn(move || {
                let endpoint = if space_preview { w!("Forma.HiFi.Shell.SpacePreview.05") } else { CLASS };
                match create_endpoint(endpoint) {
                    Ok(Some((instance, hwnd))) => {
                        let worker = Worker {
                            commands: rx,
                            events: tx,
                            available,
                            enabled: Cell::new(false),
                            hotkeys: RefCell::new(Vec::new()),
                            taskbar_created: unsafe {
                                RegisterWindowMessageW(w!("TaskbarCreated"))
                            },
                        };
                        WORKER.with(|slot| {
                            let worker = slot.get_or_init(|| worker);
                            if ready.send(Ok(Some(hwnd.0 as usize))).is_ok() {
                                let mut msg = MSG::default();
                                unsafe {
                                    while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                                        let _ = TranslateMessage(&msg);
                                        DispatchMessageW(&msg);
                                    }
                                }
                            }
                            worker.unregister(hwnd);
                            if worker.available.swap(false, Ordering::AcqRel) {
                                remove_icon(hwnd);
                                let _ = worker.events.send(ShellEvent::TrayAvailability(false));
                            }
                            unsafe {
                                let _ = DestroyWindow(hwnd);
                                let _ = UnregisterClassW(endpoint, Some(instance));
                            }
                        });
                    }
                    Ok(None) => {
                        let _ = ready.send(Ok(None));
                    }
                    Err(error) => {
                        let _ = ready.send(Err(error));
                    }
                }
                let _ = done.send(());
            })
            .map_err(|e| e.to_string())?;
        match startup
            .recv_timeout(Duration::from_secs(3))
            .map_err(|e| e.to_string())??
        {
            Some(hwnd) => Ok(WinShellStartup::Primary(Self {
                hwnd,
                commands,
                events: Some(events),
                tray,
                stopped,
            })),
            None => Ok(WinShellStartup::ActivatedExisting),
        }
    }

    pub(crate) fn take_events(&mut self) -> Option<UnboundedReceiver<ShellEvent>> {
        self.events.take()
    }

    pub(crate) fn tray_available(&self) -> bool {
        self.tray.load(Ordering::Acquire)
    }

    pub(crate) fn set_tray_enabled(&self, enabled: bool) -> bool {
        self.post(Command::Tray(enabled))
    }

    pub(crate) fn set_hotkeys(&self, bindings: Vec<HotkeyBinding>) -> bool {
        self.post(Command::Hotkeys(bindings))
    }

    fn post(&self, command: Command) -> bool {
        self.commands.send(command).is_ok()
            && unsafe {
                PostMessageW(
                    Some(HWND(self.hwnd as *mut _)),
                    COMMAND,
                    WPARAM(0),
                    LPARAM(0),
                )
                .is_ok()
            }
    }
}

impl Drop for WinShell {
    fn drop(&mut self) {
        if self.post(Command::Stop) {
            // Give Explorer a chance to remove the icon. Never wait indefinitely on Explorer.
            let _ = self.stopped.recv_timeout(Duration::from_millis(250));
        }
    }
}

// Serialize only the FindWindow / CreateWindow pair. The OS owns the endpoint's
// lifetime, so a crash cannot leave behind a lock file or a stale process ID.
struct StartupGuard(HANDLE);

impl Drop for StartupGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

fn create_endpoint(endpoint: PCWSTR) -> Result<Option<(HINSTANCE, HWND)>, String> {
    unsafe {
        let mutex = CreateMutexW(None, false, w!("Local\\Forma.HiFi.Shell.Startup"))
            .map_err(|e| e.to_string())?;
        if !matches!(
            WaitForSingleObject(mutex, 1500),
            WAIT_OBJECT_0 | WAIT_ABANDONED
        ) {
            let _ = CloseHandle(mutex);
            return Err(crate::i18n::text("等待 Forma 启动超时", "Timed out waiting for Forma.").into());
        }
        let _guard = StartupGuard(mutex);
        if let Ok(existing) = FindWindowW(endpoint, None) {
            let mut pid = 0;
            GetWindowThreadProcessId(existing, Some(&mut pid));
            if pid != 0 {
                let _ = AllowSetForegroundWindow(pid);
            }
            let mut accepted = 0;
            let sent = SendMessageTimeoutW(
                existing,
                WAKE,
                WPARAM(0),
                LPARAM(0),
                SMTO_ABORTIFHUNG,
                900,
                Some(&mut accepted),
            );
            return if sent.0 != 0 && accepted == 1 {
                Ok(None)
            } else {
                Err(crate::i18n::text("正在运行的 Forma 无法响应唤醒请求", "The running Forma window is not responding.").into())
            };
        }
        let instance = HINSTANCE::from(GetModuleHandleW(None).map_err(|e| e.to_string())?);
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: endpoint,
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(Error::from_thread().to_string());
        }
        // A message-only HWND misses Explorer's TaskbarCreated broadcast.
        match CreateWindowExW(
            WS_EX_TOOLWINDOW,
            endpoint,
            w!(""),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        ) {
            Ok(hwnd) => Ok(Some((instance, hwnd))),
            Err(e) => {
                let _ = UnregisterClassW(endpoint, Some(instance));
                Err(e.to_string())
            }
        }
    }
}

struct Worker {
    commands: mpsc::Receiver<Command>,
    events: UnboundedSender<ShellEvent>,
    available: Arc<AtomicBool>,
    enabled: Cell<bool>,
    hotkeys: RefCell<Vec<HotkeyBinding>>,
    taskbar_created: u32,
}

// Popup menus run their own message loop. Keep state on the owning thread and
// avoid holding any mutable borrow across a modal call or a shell notification.
thread_local! {
    static WORKER: OnceCell<Worker> = const { OnceCell::new() };
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let handled = WORKER.with(|slot| slot.get()?.dispatch(hwnd, msg, wp, lp));
    handled.unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wp, lp) })
}

impl Worker {
    fn dispatch(&self, hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        match msg {
            WAKE => {
                return Some(LRESULT(
                    self.events.send(ShellEvent::ShowMain).is_ok() as isize
                ));
            }
            COMMAND => {
                while let Ok(command) = self.commands.try_recv() {
                    match command {
                        Command::Tray(enabled) => {
                            self.enabled.set(enabled);
                            self.update_tray(hwnd);
                        }
                        Command::Hotkeys(bindings) => self.register(hwnd, bindings),
                        Command::Stop => {
                            unsafe {
                                let _ = EndMenu();
                                PostQuitMessage(0);
                            }
                            break;
                        }
                    }
                }
            }
            TRAY if self.available.load(Ordering::Acquire) => match lp.0 as u32 {
                WM_LBUTTONDBLCLK => {
                    let _ = self.events.send(ShellEvent::ShowMain);
                }
                WM_RBUTTONUP | WM_CONTEXTMENU => {
                    if let Some(event) = tray_menu(hwnd) {
                        let _ = self.events.send(event);
                    }
                }
                _ => {}
            },
            WM_HOTKEY => {
                if let Some(binding) = self.hotkeys.borrow().get(wp.0) {
                    // A queued WM_HOTKEY may belong to the previous configuration.
                    if hotkey_matches(*binding, lp) {
                        let _ = self.events.send(ShellEvent::Action(binding.action));
                    }
                }
            }
            WM_CLOSE => {
                let _ = self.events.send(ShellEvent::Quit);
            }
            id if id != 0 && id == self.taskbar_created && self.enabled.get() => {
                self.update_tray(hwnd)
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }

    fn update_tray(&self, hwnd: HWND) {
        let available = if self.enabled.get() {
            add_icon(hwnd)
        } else {
            if self.available.load(Ordering::Acquire) {
                remove_icon(hwnd);
            }
            false
        };
        self.available.store(available, Ordering::Release);
        let _ = self.events.send(ShellEvent::TrayAvailability(available));
    }

    fn unregister(&self, hwnd: HWND) {
        let previous = self.hotkeys.take();
        for id in 0..previous.len() {
            let _ = unsafe { UnregisterHotKey(Some(hwnd), id as i32) };
        }
    }

    fn register(&self, hwnd: HWND, bindings: Vec<HotkeyBinding>) {
        self.unregister(hwnd);
        let mut registered = Vec::new();
        let mut failures = Vec::new();
        for binding in bindings {
            let result = validate_binding(binding, &registered).and_then(|()| {
                let modifiers = HOT_KEY_MODIFIERS(binding.modifiers as u32) | MOD_NOREPEAT;
                unsafe {
                    RegisterHotKey(
                        Some(hwnd),
                        registered.len() as i32,
                        modifiers,
                        binding.key as u32,
                    )
                }
                .map_err(|e| {
                    if e.code() == HRESULT::from_win32(ERROR_HOTKEY_ALREADY_REGISTERED.0) {
                        crate::i18n::text("快捷键已被系统或其他应用占用", "Shortcut in use by Windows or another app").into()
                    } else {
                        crate::ui_format!("无法注册快捷键（{e}）", "Can’t register shortcut ({e})")
                    }
                })
            });
            match result {
                Ok(()) => registered.push(binding),
                Err(reason) => failures.push(HotkeyFailure { binding, reason }),
            }
        }
        self.hotkeys.replace(registered);
        let _ = self.events.send(ShellEvent::HotkeyResults(failures));
    }
}

const MODIFIER_MASK: u16 = HOTKEY_ALT | HOTKEY_CONTROL | HOTKEY_SHIFT | HOTKEY_WIN;

fn validate_binding(binding: HotkeyBinding, registered: &[HotkeyBinding]) -> Result<(), String> {
    if !(1..=254).contains(&binding.key) || binding.modifiers & !MODIFIER_MASK != 0 {
        return Err(crate::i18n::text("无效的按键或修饰键", "Invalid key or modifier").into());
    }
    if binding.key == VK_F12.0 {
        return Err(crate::i18n::text("F12 由系统保留给调试器", "F12 is reserved by Windows.").into());
    }
    if binding.modifiers == 0 && !(0x70..=0x87).contains(&binding.key) {
        return Err(crate::i18n::text("请为普通按键添加修饰键", "Add a modifier to this key.").into());
    }
    if registered
        .iter()
        .any(|b| b.modifiers == binding.modifiers && b.key == binding.key)
    {
        return Err(crate::i18n::text("与其他 Forma 快捷键重复", "Shortcut already in use by Forma").into());
    }
    Ok(())
}

fn hotkey_matches(binding: HotkeyBinding, lp: LPARAM) -> bool {
    binding.key == (lp.0 >> 16) as u16 && binding.modifiers == lp.0 as u16 & MODIFIER_MASK
}

fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..Default::default()
    }
}

fn add_icon(hwnd: HWND) -> bool {
    unsafe {
        // Resource 1 is embedded by forma-hifi.rc. Both LoadIcon handles are shared.
        let Ok(icon) = GetModuleHandleW(None)
            .and_then(|module| LoadIconW(Some(module.into()), PCWSTR(1 as *const u16)))
            .or_else(|_| LoadIconW(None, IDI_APPLICATION))
        else {
            return false;
        };
        let mut tip = [0; 128];
        for (dest, unit) in tip.iter_mut().zip("Forma HiFi".encode_utf16()) {
            *dest = unit;
        }
        let data = NOTIFYICONDATAW {
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: TRAY,
            hIcon: icon,
            szTip: tip,
            ..icon_data(hwnd)
        };
        Shell_NotifyIconW(NIM_ADD, &data).as_bool()
            || Shell_NotifyIconW(NIM_MODIFY, &data).as_bool()
    }
}

fn remove_icon(hwnd: HWND) {
    let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &icon_data(hwnd)) };
}

fn tray_menu(hwnd: HWND) -> Option<ShellEvent> {
    use ShellAction::*;
    use ShellEvent::{Action, HideMain, Quit, ShowMain};
    use crate::i18n::text;
    let items = [
        (text("显示主窗口", "Show Forma"), Some(ShowMain)),
        (text("隐藏主窗口", "Hide Forma"), Some(HideMain)),
        (text("迷你播放器", "Mini player"), Some(Action(ToggleMiniPlayer))),
        (text("桌面歌词", "Desktop lyrics"), Some(Action(ToggleLyrics))),
        ("", None),
        (text("播放 / 暂停", "Play / Pause"), Some(Action(TogglePlayback))),
        (text("上一首", "Previous"), Some(Action(Previous))),
        (text("下一首", "Next"), Some(Action(Next))),
        (text("收藏 / 取消收藏", "Like / Unlike"), Some(Action(ToggleFavorite))),
        (text("提高音量", "Volume up"), Some(Action(VolumeUp))),
        (text("降低音量", "Volume down"), Some(Action(VolumeDown))),
        ("", None),
        (text("退出 Forma", "Quit Forma"), Some(Quit)),
    ];
    unsafe {
        let mut pt = POINT::default();
        GetCursorPos(&mut pt).ok()?;
        let menu = CreatePopupMenu().ok()?;
        for (index, (label, event)) in items.iter().enumerate() {
            let flags = if event.is_some() {
                MF_STRING
            } else {
                MF_SEPARATOR
            };
            let wide = windows::core::HSTRING::from(*label);
            if AppendMenuW(menu, flags, index + 1, &wide).is_err() {
                let _ = DestroyMenu(menu);
                return None;
            }
        }
        let _ = SetForegroundWindow(hwnd);
        let choice = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            None,
            hwnd,
            None,
        )
        .0;
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        items.into_iter().nth((choice as usize).checked_sub(1)?)?.1
    }
}

fn native_handle(window: &gpui::Window) -> Option<HWND> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::Win32(native) = handle.as_raw() else {
        return None;
    };
    Some(HWND(native.hwnd.get() as *mut _))
}

/// Save both the current outer rectangle and the normal restore bounds.
/// Keeping the HWND also keeps the taskbar, SMTC and desktop lyrics owners.
pub(crate) struct MainFrame {
    rect: windows::Win32::Foundation::RECT,
    placement: WINDOWPLACEMENT,
    style: u32,
    topmost: bool,
    origin: POINT,
}

impl MainFrame {
    pub(crate) fn capture(win: &gpui::Window) -> Option<Self> {
        use windows::Win32::Graphics::Gdi::ClientToScreen;
        let hwnd = native_handle(win)?;
        let mut placement = WINDOWPLACEMENT {
            length: size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        let mut rect = Default::default();
        let mut origin = POINT::default();
        unsafe {
            GetWindowRect(hwnd, &mut rect).ok()?;
            GetWindowPlacement(hwnd, &mut placement).ok()?;
            ClientToScreen(hwnd, &mut origin).ok().ok()?;
            Some(Self {
                rect,
                placement,
                origin,
                style: GetWindowLongPtrW(hwnd, GWL_STYLE) as u32,
                topmost: GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0,
            })
        }
    }

    // Keep the original client origin and swapchain. The OS window region
    // limits both drawing and hit testing to the visible card. Resizing the
    // swapchain here would let DWM composite old pixels at the new origin.
    pub(crate) fn compact(&self, win: &gpui::Window, card: [f32; 4], radius: f32) -> bool {
        use windows::Win32::Graphics::Gdi::{
            ClientToScreen, CreateRoundRectRgn, DeleteObject, HGDIOBJ, SetWindowRgn,
        };
        let Some(hwnd) = native_handle(win) else {
            return false;
        };
        let scale = win.scale_factor();
        let [x, y, w, h] = card.map(|v| (v * scale).round() as i32);
        let d = (2. * radius * scale).round() as i32;
        unsafe {
            // A reversed return may already be displaced by a previous drag.
            let mut origin = POINT::default();
            let mut client = Default::default();
            if GetClientRect(hwnd, &mut client).is_err()
                || !ClientToScreen(hwnd, &mut origin).as_bool()
            {
                return false;
            }
            let style = (self.style
                & !(WS_CAPTION | WS_THICKFRAME | WS_MAXIMIZE | WS_MINIMIZE | WS_MAXIMIZEBOX).0)
                | WS_POPUP.0;
            SetWindowLongPtrW(hwnd, GWL_STYLE, style as isize);
            if SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                origin.x,
                origin.y,
                client.right,
                client.bottom,
                SWP_NOACTIVATE | SWP_FRAMECHANGED,
            )
            .is_err()
            {
                return false;
            }
            // CreateRoundRectRgn excludes its bottom/right boundary.
            let region = CreateRoundRectRgn(x, y, x + w + 1, y + h + 1, d, d);
            if region.is_invalid() {
                return false;
            }
            if SetWindowRgn(hwnd, Some(region), true) == 0 {
                let _ = DeleteObject(HGDIOBJ(region.0));
                return false;
            }
        }
        true
    }

    pub(crate) fn begin_restore(&self, win: &gpui::Window) -> [i32; 2] {
        let Some(hwnd) = native_handle(win) else {
            return [0; 2];
        };
        let mut rect = self.rect;
        unsafe {
            let _ = GetWindowRect(hwnd, &mut rect);
            let _ = windows::Win32::Graphics::Gdi::SetWindowRgn(hwnd, None, true);
        }
        [rect.left - self.origin.x, rect.top - self.origin.y]
    }

    // Only a user drag requires a translation during the return. The GPU
    // surface stays the same size even then.
    pub(crate) fn translate(&self, win: &gpui::Window, [dx, dy]: [i32; 2]) {
        if let Some(hwnd) = native_handle(win) {
            unsafe {
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    self.origin.x + dx,
                    self.origin.y + dy,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }

    pub(crate) fn restore(&self, win: &gpui::Window) {
        let Some(hwnd) = native_handle(win) else {
            return;
        };
        let order = if self.topmost {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        unsafe {
            let mut placement = self.placement;
            if self.style & WS_VISIBLE.0 == 0 {
                placement.showCmd = SW_HIDE.0 as u32;
            }
            SetWindowLongPtrW(hwnd, GWL_STYLE, self.style as isize);
            let _ = SetWindowPlacement(hwnd, &placement);
            let r = self.rect;
            let _ = SetWindowPos(
                hwnd,
                Some(order),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_FRAMECHANGED | SWP_NOACTIVATE,
            );
        }
    }
}

pub(crate) fn show_main(window: &gpui::Window) -> bool {
    native_handle(window).is_some_and(|hwnd| unsafe {
        // SW_RESTORE on an already maximized window would discard its maximized state.
        let mode = if IsIconic(hwnd).as_bool() {
            SW_RESTORE
        } else {
            SW_SHOW
        };
        let _ = ShowWindow(hwnd, mode);
        let _ = SetForegroundWindow(hwnd);
        IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool()
    })
}

pub(crate) fn hide_main(window: &gpui::Window) -> bool {
    native_handle(window).is_some_and(|hwnd| unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
        !IsWindowVisible(hwnd).as_bool()
    })
}

pub(crate) fn is_main_visible(window: &gpui::Window) -> bool {
    native_handle(window).is_some_and(|hwnd| unsafe { IsWindowVisible(hwnd).as_bool() })
}

#[cfg(test)]
pub(crate) fn visible_region(win: &gpui::Window) -> Option<windows::Win32::Foundation::RECT> {
    let mut rect = Default::default();
    let kind =
        unsafe { windows::Win32::Graphics::Gdi::GetWindowRgnBox(native_handle(win)?, &mut rect) };
    (kind.0 > 1).then_some(rect)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_bindings_are_distinct_and_round_trip() {
        let bindings = default_hotkeys();
        assert_eq!(bindings.len(), 8);
        for (i, binding) in bindings.iter().copied().enumerate() {
            assert_eq!(binding.key, VK_F1.0 + i as u16);
            assert_eq!(
                binding.modifiers,
                HOTKEY_ALT | HOTKEY_CONTROL | HOTKEY_SHIFT
            );
            assert!(validate_binding(binding, &bindings[..i]).is_ok());
            assert!(!bindings[..i].iter().any(|b| b.action == binding.action));
        }
        let json = serde_json::to_string(&bindings).unwrap();
        assert_eq!(
            serde_json::from_str::<Vec<HotkeyBinding>>(&json).unwrap(),
            bindings
        );
    }

    #[test]
    fn rejects_duplicate_chords_and_reserved_or_invalid_keys() {
        let binding = default_hotkeys()[0];
        let duplicate = HotkeyBinding {
            action: ShellAction::Next,
            ..binding
        };
        assert!(validate_binding(duplicate, &[binding]).is_err());
        for key in [0, VK_F12.0, 256] {
            assert!(validate_binding(HotkeyBinding { key, ..binding }, &[]).is_err());
        }
        assert!(
            validate_binding(
                HotkeyBinding {
                    modifiers: 16,
                    ..binding
                },
                &[]
            )
            .is_err()
        );
    }

    #[test]
    fn queued_hotkey_must_still_match_after_rebinding() {
        let binding = default_hotkeys()[0];
        let lp = LPARAM(((binding.key as isize) << 16) | binding.modifiers as isize);
        assert!(hotkey_matches(binding, lp));
        assert!(!hotkey_matches(
            HotkeyBinding {
                key: binding.key + 1,
                ..binding
            },
            lp
        ));
        assert!(!hotkey_matches(
            HotkeyBinding {
                modifiers: HOTKEY_CONTROL,
                ..binding
            },
            lp
        ));
    }
}
