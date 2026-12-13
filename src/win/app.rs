//! Hidden window, tray icon and message loop. Everything runs on this one thread; Core Audio
//! callbacks only post `WM_AUDIO_CHANGED` here. Idle = blocked in `GetMessageW`, no timers.

use super::audio::{self, Audio};
use super::icon::{self, Glyph, Look};
use super::{startup, store};
use jackflip::logic::{self, Defaults, Device, Role, Slot, Toggle};
use jackflip::settings::Settings;
use std::cell::RefCell;
use std::sync::atomic::{AtomicU32, Ordering};
use windows::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM,
};
use windows::Win32::System::Com::{
    COINIT_DISABLE_OLE1DDE, COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_INFO, NIIF_RESPECT_QUIET_TIME,
    NIIF_WARNING, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NIN_SELECT,
    NOTIFY_ICON_INFOTIP_FLAGS, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, ChangeWindowMessageFilterEx, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
    DestroyIcon, DestroyMenu, DispatchMessageW, FindWindowW, GetMessageW, GetSystemMetrics, HICON,
    HMENU, KillTimer, MENU_ITEM_FLAGS, MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING,
    MF_UNCHECKED, MSG, MSGFLT_ALLOW, PBT_APMRESUMEAUTOMATIC, PostMessageW, PostQuitMessage,
    RegisterClassExW, RegisterWindowMessageW, SM_MENUDROPALIGNMENT, SetForegroundWindow, SetTimer,
    TPM_LEFTALIGN, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTALIGN, TPM_RIGHTBUTTON, TrackPopupMenuEx,
    TranslateMessage, WM_APP, WM_CLOSE, WM_CONTEXTMENU, WM_DESTROY, WM_DISPLAYCHANGE,
    WM_DPICHANGED, WM_NULL, WM_POWERBROADCAST, WM_SETTINGCHANGE, WM_THEMECHANGED, WM_TIMER,
    WNDCLASSEXW, WS_EX_TOOLWINDOW, WS_OVERLAPPED,
};
use windows::core::{HSTRING, PCWSTR, w};

const CLASS: PCWSTR = w!("jackflip.tray");
const WM_TRAY: u32 = WM_APP + 1;
const WM_AUDIO_CHANGED: u32 = WM_APP + 2;
const WM_REMOTE_TOGGLE: u32 = WM_APP + 3;
const WM_REMOTE_HELLO: u32 = WM_APP + 4;
const TRAY_ID: u32 = 1;
const TIMER_AUDIO_RETRY: usize = 1;
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;

const CMD_KEEP_ROLES: usize = 10;
const CMD_STARTUP: usize = 11;
const CMD_EXIT: usize = 12;
const CMD_DEVICE: usize = 1000;
const CMD_PIN_SPEAKER: usize = 2000;
const CMD_PIN_HEADSET: usize = 3000;

static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

thread_local! {
    // Already a `const` initializer; the lint misfires on this expansion under build-std.
    #[allow(clippy::missing_const_for_thread_local)]
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Runs `f` on the app state. Returns `None` if the state is busy (re-entrant message) or gone.
fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|cell| {
        let mut guard = cell.try_borrow_mut().ok()?;
        guard.as_mut().map(f)
    })
}

pub fn run() {
    let toggle_arg = std::env::args()
        .skip(1)
        .any(|a| a.eq_ignore_ascii_case("--toggle"));
    unsafe {
        // One instance per user session. A second launch pokes the first one and exits.
        let mutex = CreateMutexW(None, false, w!(r"Local\jackflip.single-instance"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if let Ok(other) = FindWindowW(CLASS, PCWSTR::null()) {
                let msg = if toggle_arg {
                    WM_REMOTE_TOGGLE
                } else {
                    WM_REMOTE_HELLO
                };
                let _ = PostMessageW(Some(other), msg, WPARAM(0), LPARAM(0));
            }
            return;
        }
        let _instance_guard = mutex;

        // MTA: Core Audio calls never pump messages here, so the window procedure is never
        // re-entered in the middle of a state change.
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED | COINIT_DISABLE_OLE1DDE);

        let hinst = GetModuleHandleW(PCWSTR::null())
            .map(|m| HINSTANCE(m.0))
            .unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst,
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassExW(&wc);
        // A hidden top-level window, not HWND_MESSAGE: message-only windows never receive
        // broadcasts, and TaskbarCreated / WM_SETTINGCHANGE are broadcasts.
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            CLASS,
            w!("jackflip"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hinst),
            None,
        ) else {
            CoUninitialize();
            return;
        };

        let tc = RegisterWindowMessageW(w!("TaskbarCreated"));
        TASKBAR_CREATED.store(tc, Ordering::Release);
        if tc != 0 {
            let _ = ChangeWindowMessageFilterEx(hwnd, tc, MSGFLT_ALLOW, None);
        }

        let loaded = store::load();
        let first_run = loaded.is_none();
        let mut app = App {
            hwnd,
            audio: None,
            settings: loaded.unwrap_or_default(),
            devices: Vec::new(),
            defaults: Defaults::default(),
            icon: None,
            look: None,
            tip: String::new(),
            added: false,
            last_flip: None,
            audio_retries: 0,
        };
        if first_run {
            startup::enable();
            store::save(&app.settings);
        } else {
            startup::repair_path();
        }
        app.connect_audio();
        app.refresh();
        app.update_tray(true);
        APP.with(|cell| *cell.borrow_mut() = Some(app));
        if toggle_arg {
            with_app(App::flip);
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        APP.with(|cell| drop(cell.borrow_mut().take()));
        CoUninitialize();
    }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let tc = TASKBAR_CREATED.load(Ordering::Acquire);
    if tc != 0 && msg == tc {
        // Explorer restarted: our icon is gone. Re-add it (DPI may differ now, too).
        with_app(|a| {
            a.added = false;
            a.look = None;
            a.update_tray(true);
        });
        return LRESULT(0);
    }
    match msg {
        WM_TRAY => {
            match (lp.0 as u32) & 0xFFFF {
                NIN_SELECT | NIN_KEYSELECT => {
                    with_app(App::click);
                }
                WM_CONTEXTMENU => {
                    let x = (wp.0 & 0xFFFF) as u16 as i16 as i32;
                    let y = ((wp.0 >> 16) & 0xFFFF) as u16 as i16 as i32;
                    show_menu(hwnd, x, y);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_AUDIO_CHANGED => {
            audio::take_pending();
            if with_app(App::refresh).is_none() {
                unsafe {
                    let _ = PostMessageW(Some(hwnd), WM_AUDIO_CHANGED, WPARAM(0), LPARAM(0));
                }
            }
            LRESULT(0)
        }
        WM_REMOTE_TOGGLE => {
            with_app(App::flip);
            LRESULT(0)
        }
        WM_REMOTE_HELLO => {
            with_app(|a| {
                a.balloon(
                    "jackflip is already running. Windows 11 may keep new tray icons under the ^ overflow arrow.",
                    NIIF_INFO,
                )
            });
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_AUDIO_RETRY => {
            with_app(App::retry_audio);
            LRESULT(0)
        }
        WM_SETTINGCHANGE | WM_THEMECHANGED | WM_DISPLAYCHANGE | WM_DPICHANGED => {
            // Theme or DPI may have changed; update_tray only redraws if the look differs.
            with_app(|a| a.update_tray(false));
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        WM_POWERBROADCAST => {
            if wp.0 as u32 == PBT_APMRESUMEAUTOMATIC {
                with_app(App::refresh);
            }
            LRESULT(1)
        }
        WM_DESTROY => {
            // Remove the icon while the window still exists.
            with_app(App::remove_icon);
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

fn show_menu(hwnd: HWND, x: i32, y: i32) {
    // Build with the state borrowed, then release it: TrackPopupMenuEx runs a modal loop
    // that keeps dispatching (audio refreshes may arrive while the menu is open).
    let Some(Some((menu, snapshot))) = with_app(|a| a.build_menu()) else {
        return;
    };
    unsafe {
        // Without this the menu does not close when the user clicks elsewhere.
        let _ = SetForegroundWindow(hwnd);
        let align = if GetSystemMetrics(SM_MENUDROPALIGNMENT) != 0 {
            TPM_RIGHTALIGN
        } else {
            TPM_LEFTALIGN
        };
        let flags = TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY | align;
        let cmd = TrackPopupMenuEx(menu, flags.0, x, y, hwnd, None).0 as usize;
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        if cmd != 0 {
            with_app(|a| a.command(cmd, &snapshot));
        }
    }
}

fn append(menu: HMENU, flags: MENU_ITEM_FLAGS, id: usize, text: &str) {
    let text = HSTRING::from(text);
    unsafe {
        let _ = AppendMenuW(menu, flags, id, PCWSTR(text.as_ptr()));
    }
}

struct App {
    hwnd: HWND,
    audio: Option<Audio>,
    settings: Settings,
    devices: Vec<Device>,
    defaults: Defaults,
    icon: Option<HICON>,
    look: Option<Look>,
    tip: String,
    added: bool,
    last_flip: Option<u64>,
    audio_retries: u32,
}

impl Drop for App {
    fn drop(&mut self) {
        self.remove_icon();
        if let Some(i) = self.icon.take() {
            unsafe {
                let _ = DestroyIcon(i);
            }
        }
    }
}

impl App {
    fn remove_icon(&mut self) {
        if self.added {
            let nid = self.nid();
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            }
            self.added = false;
        }
    }

    fn connect_audio(&mut self) {
        // Drop the old connection first so its notification callback is unregistered.
        self.audio = None;
        let connected = Audio::new().and_then(|mut a| {
            a.listen(self.hwnd, WM_AUDIO_CHANGED)?;
            Ok(a)
        });
        match connected {
            Ok(a) => {
                self.audio = Some(a);
                self.audio_retries = 0;
            }
            Err(_) => self.schedule_retry(),
        }
    }

    /// Only used while the audio service is unavailable (e.g. very early at sign-in).
    fn schedule_retry(&mut self) {
        const DELAYS: [u32; 6] = [1_000, 2_000, 5_000, 10_000, 30_000, 60_000];
        let delay = DELAYS[(self.audio_retries as usize).min(DELAYS.len() - 1)];
        self.audio_retries = self.audio_retries.saturating_add(1);
        unsafe {
            SetTimer(Some(self.hwnd), TIMER_AUDIO_RETRY, delay, None);
        }
    }

    fn retry_audio(&mut self) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_AUDIO_RETRY);
        }
        self.connect_audio();
        self.refresh();
    }

    fn refresh(&mut self) {
        let mut list = self.audio.as_ref().map(Audio::active_outputs);
        if matches!(list, Some(Err(_))) {
            // The audio service restarted underneath us: reconnect once.
            self.connect_audio();
            list = self.audio.as_ref().map(Audio::active_outputs);
        }
        self.devices = match list {
            Some(Ok(v)) => v,
            _ => Vec::new(),
        };
        self.defaults = self.audio.as_ref().map(Audio::defaults).unwrap_or_default();

        // A slot the user never pinned is filled from Windows' own form factors, also later
        // (e.g. headphones plugged in for the first time after jackflip started).
        let mut dirty = false;
        if self.settings.pair.speaker.is_none() || self.settings.pair.headset.is_none() {
            let guess = logic::auto_pair(&self.devices, &self.defaults);
            let pair = &mut self.settings.pair;
            if pair.speaker.is_none()
                && let Some(g) = guess.speaker
                && pair.headset.as_ref() != Some(&g)
            {
                pair.speaker = Some(g);
                dirty = true;
            }
            if pair.headset.is_none()
                && let Some(g) = guess.headset
                && pair.speaker.as_ref() != Some(&g)
            {
                pair.headset = Some(g);
                dirty = true;
            }
        }
        dirty |= self.remember_names();
        if dirty {
            store::save(&self.settings);
        }

        if self.settings.keep_roles_together
            && let (Some(audio), Some(console)) = (&self.audio, self.defaults.console.clone())
        {
            let fix = logic::roles_to_align(&self.defaults);
            if !fix.is_empty() && audio.set_default(&console, &fix).is_ok() {
                self.defaults = audio.defaults();
            }
        }
        self.update_tray(false);
    }

    /// Keeps the stored names of pinned devices current while they are visible.
    fn remember_names(&mut self) -> bool {
        let mut changed = false;
        for slot in [Slot::Speaker, Slot::Headset] {
            let Some(id) = self.settings.pair.get(slot) else {
                continue;
            };
            if let Some(dev) = self.devices.iter().find(|d| d.id == id)
                && self.settings.name(slot) != Some(dev.name.as_str())
            {
                let name = dev.name.clone();
                self.settings.set_name(slot, Some(name));
                changed = true;
            }
        }
        changed
    }

    fn click(&mut self) {
        let now = unsafe { GetTickCount64() };
        if logic::is_echo_click(now, self.last_flip, unsafe { GetDoubleClickTime() }) {
            return;
        }
        self.last_flip = Some(now);
        self.flip();
    }

    fn flip(&mut self) {
        if self.audio.is_none() {
            self.balloon("Windows audio isn't available yet.", NIIF_WARNING);
            return;
        }
        // Notifications are asynchronous; read the live state before deciding.
        self.refresh();
        match logic::toggle(
            &self.settings.pair,
            self.defaults.console.as_deref(),
            &self.devices,
        ) {
            Toggle::Switch { to, .. } => self.switch_to(&to),
            Toggle::NotConfigured => self.balloon(
                "Right-click the icon and pick your Speaker and Headset.",
                NIIF_INFO,
            ),
            Toggle::Unavailable(slot) => {
                let name = self.settings.name(slot).unwrap_or("the pinned device");
                let text = format!(
                    "{} not available: {} is unplugged or disabled.",
                    slot.label(),
                    name
                );
                self.balloon(&text, NIIF_WARNING);
            }
        }
    }

    /// Makes `id` the default for all three roles, so apps that follow the communications
    /// device (Discord, Teams, Zoom) move along with everything else.
    fn switch_to(&mut self, id: &str) {
        let result = self.audio.as_ref().map(|a| a.set_default(id, &Role::ALL));
        if let Some(Err(e)) = result {
            let text = format!("Couldn't switch output: {}", e.message());
            self.balloon(&text, NIIF_WARNING);
        }
        self.refresh();
    }

    fn current(&self) -> (Glyph, Option<Slot>, Option<String>) {
        if self.audio.is_none() {
            return (Glyph::Missing, None, None);
        }
        let console = self.defaults.console.as_deref();
        let slot = self.settings.pair.slot_of(console);
        let name = console.and_then(|id| {
            self.devices
                .iter()
                .find(|d| d.id == id)
                .map(|d| d.name.clone())
        });
        let glyph = match (slot, console) {
            (Some(Slot::Speaker), _) => Glyph::Speaker,
            (Some(Slot::Headset), _) => Glyph::Headphone,
            (None, Some(_)) => Glyph::Other,
            (None, None) => Glyph::Missing,
        };
        (glyph, slot, name)
    }

    fn nid(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: TRAY_ID,
            ..Default::default()
        }
    }

    fn update_tray(&mut self, force: bool) {
        let (glyph, slot, name) = self.current();
        let look = Look {
            glyph,
            size: icon::tray_icon_size(),
            light: icon::taskbar_is_light(),
        };
        let tip = if self.audio.is_none() {
            "jackflip · Windows audio not available".to_owned()
        } else {
            logic::tooltip(slot, name.as_deref())
        };
        let look_changed = self.look != Some(look);
        if look_changed && let Some(new) = icon::create(look) {
            if let Some(old) = self.icon.replace(new) {
                unsafe {
                    let _ = DestroyIcon(old);
                }
            }
            self.look = Some(look);
        }
        if !force && !look_changed && self.added && tip == self.tip {
            return;
        }
        self.tip = tip;

        let mut nid = self.nid();
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        nid.uCallbackMessage = WM_TRAY;
        nid.hIcon = self.icon.unwrap_or_default();
        let tip_w = logic::to_wide_fixed(&self.tip, nid.szTip.len());
        nid.szTip[..tip_w.len()].copy_from_slice(&tip_w);
        unsafe {
            if self.added && !Shell_NotifyIconW(NIM_MODIFY, &nid).as_bool() {
                self.added = false;
            }
            if !self.added && Shell_NotifyIconW(NIM_ADD, &nid).as_bool() {
                nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                let _ = Shell_NotifyIconW(NIM_SETVERSION, &nid);
                self.added = true;
            }
            // If NIM_ADD failed the taskbar isn't up yet; TaskbarCreated brings us back.
        }
    }

    fn balloon(&self, text: &str, kind: NOTIFY_ICON_INFOTIP_FLAGS) {
        if !self.added {
            return;
        }
        let mut nid = self.nid();
        nid.uFlags = NIF_INFO;
        let body = logic::to_wide_fixed(text, nid.szInfo.len());
        nid.szInfo[..body.len()].copy_from_slice(&body);
        let title = logic::to_wide_fixed("jackflip", nid.szInfoTitle.len());
        nid.szInfoTitle[..title.len()].copy_from_slice(&title);
        nid.dwInfoFlags = kind | NIIF_RESPECT_QUIET_TIME;
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    fn build_menu(&self) -> Option<(HMENU, Vec<Device>)> {
        let snapshot = self.devices.clone();
        let console = self.defaults.console.as_deref();
        let pair = &self.settings.pair;
        unsafe {
            let menu = CreatePopupMenu().ok()?;
            if snapshot.is_empty() {
                append(menu, MF_STRING | MF_GRAYED, 0, "No active output devices");
            }
            for (i, d) in snapshot.iter().enumerate() {
                let mut label = logic::menu_label(&d.name);
                if let Some(slot) = pair.slot_of(Some(&d.id)) {
                    label.push('\t');
                    label.push_str(slot.label());
                }
                let check = if console == Some(d.id.as_str()) {
                    MF_CHECKED
                } else {
                    MF_UNCHECKED
                };
                append(menu, MF_STRING | check, CMD_DEVICE + i, &label);
            }
            append(menu, MF_SEPARATOR, 0, "");
            for (slot, base) in [
                (Slot::Speaker, CMD_PIN_SPEAKER),
                (Slot::Headset, CMD_PIN_HEADSET),
            ] {
                let Ok(sub) = CreatePopupMenu() else { continue };
                let pinned = pair.get(slot);
                for (i, d) in snapshot.iter().enumerate() {
                    let check = if pinned == Some(d.id.as_str()) {
                        MF_CHECKED
                    } else {
                        MF_UNCHECKED
                    };
                    append(
                        sub,
                        MF_STRING | check,
                        base + i,
                        &logic::menu_label(&d.name),
                    );
                }
                if let Some(id) = pinned
                    && !snapshot.iter().any(|d| d.id == id)
                {
                    let name = self.settings.name(slot).unwrap_or("Pinned device");
                    let label = format!("{} (not available)", logic::menu_label(name));
                    append(sub, MF_STRING | MF_GRAYED | MF_CHECKED, 0, &label);
                }
                append(menu, MF_POPUP, sub.0 as usize, slot.label());
            }
            append(menu, MF_SEPARATOR, 0, "");
            let on = |b: bool| if b { MF_CHECKED } else { MF_UNCHECKED };
            append(
                menu,
                MF_STRING | on(self.settings.keep_roles_together),
                CMD_KEEP_ROLES,
                "Keep roles together",
            );
            append(
                menu,
                MF_STRING | on(startup::is_enabled()),
                CMD_STARTUP,
                "Start with Windows",
            );
            append(menu, MF_SEPARATOR, 0, "");
            append(menu, MF_STRING, CMD_EXIT, "Exit");
            Some((menu, snapshot))
        }
    }

    fn command(&mut self, cmd: usize, snapshot: &[Device]) {
        let pick = |base: usize| {
            cmd.checked_sub(base)
                .filter(|&i| i < snapshot.len() && cmd < base + 1000)
                .map(|i| &snapshot[i])
        };
        match cmd {
            CMD_EXIT => unsafe {
                let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            },
            CMD_KEEP_ROLES => {
                self.settings.keep_roles_together = !self.settings.keep_roles_together;
                store::save(&self.settings);
                self.refresh();
            }
            CMD_STARTUP => {
                if startup::is_enabled() {
                    startup::disable();
                } else if !startup::enable() {
                    self.balloon("Couldn't turn on Start with Windows.", NIIF_WARNING);
                }
            }
            _ if cmd >= CMD_PIN_HEADSET => {
                if let Some(d) = pick(CMD_PIN_HEADSET) {
                    self.pin(Slot::Headset, d.id.clone());
                }
            }
            _ if cmd >= CMD_PIN_SPEAKER => {
                if let Some(d) = pick(CMD_PIN_SPEAKER) {
                    self.pin(Slot::Speaker, d.id.clone());
                }
            }
            _ if cmd >= CMD_DEVICE => {
                if let Some(d) = pick(CMD_DEVICE) {
                    let id = d.id.clone();
                    self.switch_to(&id);
                }
            }
            _ => {}
        }
    }

    fn pin(&mut self, slot: Slot, id: String) {
        let swapped_out = self.settings.name(slot).map(str::to_owned);
        let before = self.settings.pair.clone();
        self.settings.pair = before.pin(slot, &id);
        // If pinning swapped the two devices, carry the other slot's name over too.
        let other = match slot {
            Slot::Speaker => Slot::Headset,
            Slot::Headset => Slot::Speaker,
        };
        if before.get(other) == Some(id.as_str()) {
            self.settings.set_name(other, swapped_out);
        }
        self.settings.set_name(slot, None);
        self.remember_names();
        store::save(&self.settings);
        self.update_tray(false);
    }
}
