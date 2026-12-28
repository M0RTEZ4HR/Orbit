//! UI thread. All I/O except the explicit startup toggle runs in the vault worker.
use crate::{
    automation::{Field, Op},
    engine::{Notice, Report, Scope, Task, Worker},
    floating::{Area, Button, Dock, Event},
    model::*,
    paint::*,
    platform::wide,
    tray::{self, TRAY, Tray},
    view::{Action, HEIGHT, Page, State, Tab, WIDTH},
};
use std::{
    cell::RefCell,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
    UI::{
        Controls::{EM_SETLIMITTEXT, EM_SETSEL, WM_MOUSELEAVE},
        HiDpi::*,
        Input::KeyboardAndMouse::*,
        WindowsAndMessaging::*,
    },
};

const SHOW: u32 = WM_APP + 13;
thread_local! {static APP:RefCell<Option<App>>=const{RefCell::new(None)};}
struct App {
    hwnd: HWND,
    canvas: Canvas,
    scale: f32,
    state: State,
    worker: Option<Worker>,
    tray: Tray,
    edit: HWND,
    font: HFONT,
    taskbar: u32,
    next: Instant,
    last: i64,
    pending: Option<Task>,
    quitting: bool,
    recent: Instant,
    button: Option<Button>,
    last_indicator: Option<(u64, u8)>,
    next_retry: Instant,
}

impl App {
    fn post(&mut self, task: Task) {
        if self.state.demo {
            self.simulate(task);
            return;
        }
        if self.state.busy {
            return;
        }
        self.state.busy = self.worker.as_ref().is_some_and(|w| w.send(task.clone()));
        self.state.status = if !self.state.busy {
            Notice::Failed(Error::Busy)
        } else if matches!(task, Task::Refresh(_) | Task::Auto(_)) {
            Notice::Refreshing
        } else if matches!(task, Task::Login(_)) {
            Notice::Browser
        } else {
            Notice::Working
        };
        self.pending = Some(task);
        self.state.focus = None;
        self.repaint();
    }
    fn simulate(&mut self, task: Task) {
        let preview_refresh = matches!(task, Task::Refresh(_));
        let s = &mut self.state;
        match task {
            Task::Prefs(p) => s.prefs = p,
            Task::Switch(id) => {
                for c in &mut s.cards {
                    if c.provider == s.provider {
                        c.active = c.id == id;
                        if c.active {
                            c.last_used = Some(now())
                        }
                    }
                }
                s.go(Page::Home);
            }
            Task::Note(id, text) => {
                if let Some(c) = s.cards.iter_mut().find(|c| c.id == id) {
                    c.note = clean(&text, 48);
                }
                s.go(Page::Detail(id))
            }
            Task::Reorder(id, down) => {
                if let Some(i) = s.cards.iter().position(|c| c.id == id) {
                    let j = if down { i + 1 } else { i.saturating_sub(1) };
                    if j < s.cards.len() {
                        s.cards.swap(i, j)
                    }
                }
            }
            Task::Remove(id) => {
                s.cards.retain(|c| c.id != id || c.active);
                s.go(Page::Home)
            }
            Task::Refresh(scope) => {
                for c in s.cards.iter_mut().filter(|c| scope.includes(c)) {
                    c.usage.checked = now();
                }
            }
            _ => {
                s.go(Page::Home);
            }
        }
        s.status = if preview_refresh {
            Notice::Refreshed
        } else {
            Notice::Demo
        };
        self.recent = Instant::now();
        self.tray.update(s, false);
        self.repaint();
    }
    fn report(&mut self, r: Report) {
        let s = &mut self.state;
        s.cards = r.cards;
        s.control.quota = s
            .cards
            .iter()
            .find(|c| c.active && c.provider == Provider::Codex && c.issue.is_none())
            .map(|c| {
                c.windows(0).map(|w| {
                    w.filter(|v| v.reset.is_some_and(|t| t > now()))
                        .map(|v| v.left)
                })
            })
            .unwrap_or_default();
        s.prefs = r.prefs;
        s.control.language(s.prefs.locale);
        s.status = r.status;
        s.busy = !r.done;
        let mut refresh = None;
        if r.done {
            self.recent = Instant::now();
            let completed = self.pending.take();
            if matches!(completed, Some(Task::Auto(_))) && !self.quitting {
                if s.status == Notice::Switched
                    && r.selected
                        .is_some_and(|id| s.get(id).is_some_and(|c| c.active))
                {
                    if let Err(e) = s.control.after_switch() {
                        s.status = Notice::Failed(e)
                    }
                } else if matches!(s.status, Notice::Reopen | Notice::Failed(_)) {
                    s.control.next_check = now() + 180;
                }
            }
            if !matches!(s.status, Notice::Failed(_)) {
                match completed {
                    Some(Task::Switch(id)) => {
                        s.control.invalidate();
                        if let Some(c) = s.get(id) {
                            s.provider = c.provider;
                        }
                        s.go(Page::Home);
                    }
                    Some(Task::Remove(_)) => s.go(Page::Home),
                    Some(Task::Current(_) | Task::Login(_) | Task::Import) => {
                        s.go(Page::Home);
                        if let Some(id) = r.selected
                            && let Some(c) = s.get(id)
                        {
                            s.provider = c.provider;
                        }
                        if s.prefs.poll {
                            refresh = Some(Task::Refresh(r.selected.map_or(Scope::All, Scope::One)))
                        }
                    }
                    Some(Task::Note(id, _)) => s.go(Page::Detail(id)),
                    Some(Task::Load) if s.prefs.poll && !s.cards.is_empty() => {
                        refresh = Some(Task::Refresh(Scope::All))
                    }
                    _ => {}
                }
            }
            self.tray.update(s, false);
            if self.quitting {
                unsafe { PostQuitMessage(0) }
                return;
            }
        }
        if let Some(t) = refresh {
            self.post(t);
        }
        self.repaint();
    }
    fn tick(&mut self) {
        while let Some(r) = self.worker.as_ref().and_then(|w| w.reports.try_recv().ok()) {
            self.report(r);
        }
        if self.state.refreshing() {
            self.state.spin = (self.state.spin + 36) % 360;
            self.repaint();
        }
        let time = now();
        // Drain callbacks on the UI timer. Do not wait for the one-second display tick.
        let locked = self.state.busy
            || !self.edit.is_null()
            || matches!(
                self.state.page,
                Page::Switch(_) | Page::Remove(_) | Page::Choices(_)
            );
        let prior = self.state.control.revision;
        let watching = unsafe { IsWindowVisible(self.hwnd) } != 0
            && matches!(
                self.state.page,
                Page::Control(Tab::Project) | Page::Choices(_)
            );
        if !self.state.busy {
            self.state.control.sync_if_due(watching)
        }
        if let Some(e) = self.state.control.poll(locked) {
            self.state.status = Notice::Failed(e)
        }
        if prior != self.state.control.revision && watching {
            self.state.pressed = None;
            self.state.focus = None;
            self.state.over = None;
            self.state.hits.clear();
        }
        if std::mem::take(&mut self.state.control.remote_cancel)
            && matches!(self.pending, Some(Task::Auto(_)))
            && let Some(w) = &self.worker
        {
            w.cancel()
        }
        if time == self.last {
            return;
        }
        self.last = time;
        if !locked
            && !self.state.demo
            && self.state.control.plan.enabled()
            && !self.state.control.busy()
            && !self.state.control.settings_busy()
            && time >= self.state.control.next_check
            && self
                .state
                .cards
                .iter()
                .any(|c| c.active && c.provider == Provider::Codex)
            && matches!(self.state.page, Page::Home | Page::Control(_))
        {
            self.state.control.next_check = time + 120;
            self.post(Task::Auto(self.state.control.plan.mode));
        }
        let value = self.state.indicator(time);
        if value != self.last_indicator
            || (!self.tray.registered() && Instant::now() >= self.next_retry)
        {
            self.tray.update(&self.state, false);
            self.last_indicator = value;
            self.next_retry = Instant::now() + Duration::from_secs(3);
            if let Some(b) = &self.button {
                b.invalidate();
            }
        }
        if self.recent.elapsed() > Duration::from_secs(8)
            && !self.state.busy
            && matches!(
                self.state.status,
                Notice::Switched
                    | Notice::Saved
                    | Notice::Refreshed
                    | Notice::Removed
                    | Notice::Imported(..)
            )
        {
            self.state.status = Notice::Ready;
        }
        if !self.state.demo
            && !self.state.busy
            && self.state.prefs.poll
            && !self.state.cards.is_empty()
            && self.state.page == Page::Home
            && Instant::now() >= self.next
        {
            self.next = Instant::now() + Duration::from_secs(300);
            self.post(Task::Refresh(Scope::All));
        }
        if unsafe { IsWindowVisible(self.hwnd) } != 0 {
            self.repaint();
        }
    }
    fn repaint(&self) {
        if let Some(b) = &self.button {
            b.invalidate();
        }
        unsafe {
            InvalidateRect(self.hwnd, null(), 0);
        }
    }
    fn edit_done(&mut self) -> String {
        let mut buf = [0u16; 1025];
        unsafe {
            if self.edit.is_null() {
                return String::new();
            }
            let n = GetWindowTextW(self.edit, buf.as_mut_ptr(), buf.len() as i32);
            DestroyWindow(self.edit);
            self.edit = null_mut();
            DeleteObject(self.font);
            self.font = null_mut();
            SetFocus(self.hwnd);
            String::from_utf16_lossy(&buf[..n as usize])
        }
    }
    fn edit_start(&mut self, id: u64) {
        let Some(card) = self.state.get(id) else {
            return;
        };
        let value = wide(&card.note);
        self.state.go(Page::Note(id));
        self.make_edit(value, 48, false);
    }
    fn make_edit(&mut self, value: Vec<u16>, limit: usize, secret: bool) {
        let rtl = self.state.prefs.locale.rtl()
            && !matches!(self.state.page, Page::Input(Field::Owner | Field::Token));
        let px = |n: i32| (n as f32 * self.scale).round() as i32;
        unsafe {
            self.edit = CreateWindowExW(
                if rtl { WS_EX_RTLREADING } else { 0 },
                wide("EDIT").as_ptr(),
                value.as_ptr(),
                WS_CHILD
                    | WS_VISIBLE
                    | WS_TABSTOP
                    | ES_AUTOHSCROLL as u32
                    | if secret { ES_PASSWORD as u32 } else { 0 }
                    | if rtl { ES_RIGHT as u32 } else { 0 },
                px(30),
                px(364),
                px(408),
                px(30),
                self.hwnd,
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            self.font = CreateFontW(
                -px(18),
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                1,
                0,
                0,
                5,
                0,
                wide("Segoe UI").as_ptr(),
            );
            SendMessageW(self.edit, WM_SETFONT, self.font as usize, 1);
            SendMessageW(self.edit, EM_SETLIMITTEXT, limit, 0);
            SendMessageW(self.edit, EM_SETSEL, 0, -1);
            SetFocus(self.edit);
        }
    }
    fn quit(&mut self) {
        self.state.control.stop();
        if self.state.busy {
            self.quitting = true;
            if let Some(w) = &self.worker {
                w.cancel()
            }
        } else {
            unsafe {
                PostQuitMessage(0);
            }
        }
    }
    fn hide(&mut self) {
        self.edit_done();
        self.state.go(Page::Home);
        if !self.tray.registered() && !self.button.as_ref().is_some_and(Button::visible) {
            self.tray.update(&self.state, false);
            if !self.tray.registered() {
                if let Some(b) = &self.button {
                    self.state.floating = true;
                    b.display(true, false);
                } else {
                    self.state.status = Notice::Failed(Error::Storage);
                    self.repaint();
                    return;
                }
            }
        }
        unsafe {
            ShowWindow(self.hwnd, SW_HIDE);
        }
    }
    fn show(&mut self) {
        let dock = self.button.as_ref().filter(|b| b.visible()).map(|b| b.dock);
        let (x, y, w, h, scale) = geometry(dock);
        if ((self.scale - scale).abs() > 0.001 || self.canvas.width != w || self.canvas.height != h)
            && let Ok(canvas) = Canvas::new(w, h, scale)
        {
            self.scale = scale;
            self.canvas = canvas;
            unsafe {
                let region = CreateRoundRectRgn(0, 0, w + 1, h + 1, 28, 28);
                if SetWindowRgn(self.hwnd, region, 1) == 0 {
                    DeleteObject(region);
                }
            }
        }
        unsafe {
            SetWindowPos(self.hwnd, HWND_TOP, x, y, w, h, SWP_SHOWWINDOW);
            SetForegroundWindow(self.hwnd);
            SetFocus(if self.edit.is_null() {
                self.hwnd
            } else {
                self.edit
            });
        }
        self.repaint();
    }
    fn menu(&mut self) {
        match self.tray.menu(&self.state) {
            1 => self.show(),
            2 => {
                self.action(Action::Settings);
                self.show()
            }
            3 => self.quit(),
            4 => self.action(Action::Floating),
            _ => {}
        }
    }
    fn action(&mut self, a: Action) {
        use Action::*;
        let s = &mut self.state;
        s.focus = None;
        let p = s.provider;
        match a {
            Hide => self.hide(),
            Quit => self.quit(),
            Back => match s.page {
                Page::Choices(_) => s.go(Page::Control(Tab::Project)),
                Page::Input(f) => {
                    self.edit_done();
                    self.state.go(Page::Control(f.tab()));
                }
                Page::Home => self.hide(),
                Page::Note(id) => {
                    self.edit_done();
                    self.state.go(Page::Detail(id))
                }
                Page::Remove(id) => s.go(Page::Detail(id)),
                _ => s.go(Page::Home),
            },
            Cancel => {
                if let Some(w) = &self.worker {
                    w.cancel()
                }
            }
            Settings => {
                self.edit_done();
                self.state.go(Page::Settings)
            }
            Controls(t) => {
                s.go(Page::Control(t));
                if t == Tab::Project && !s.busy {
                    s.control.sync_if_due(true)
                }
            }
            ActiveFilter(active) => {
                s.active_filter = active;
                s.go(Page::Choices(crate::automation::List::Threads));
            }
            Choose(l) => {
                s.go(Page::Choices(l));
                s.control.sync_if_due(true)
            }
            Input(f) => {
                if s.demo && f != Field::Prompt {
                    s.status = Notice::Demo;
                    return;
                }
                let value = match f {
                    Field::Prompt => s
                        .control
                        .plan
                        .current()
                        .map(|j| j.prompt.clone())
                        .unwrap_or_default(),
                    Field::Owner if s.control.owner != 0 => s.control.owner.to_string(),
                    _ => String::new(),
                };
                s.go(Page::Input(f));
                self.make_edit(
                    wide(&value),
                    if f == Field::Prompt { 1024 } else { 160 },
                    f == Field::Token,
                );
            }
            Operate(op) => {
                if op == Op::Stop
                    && matches!(self.pending, Some(Task::Auto(_)))
                    && let Some(w) = &self.worker
                {
                    w.cancel()
                }
                match s.control.apply(op) {
                    Ok(()) => {
                        if matches!(op, Op::Choose(..)) {
                            s.go(Page::Control(Tab::Project))
                        }
                        s.status = if s.demo { Notice::Demo } else { Notice::Ready };
                    }
                    Err(e) => s.status = Notice::Failed(e),
                }
            }
            Add => s.go(Page::Add),
            Provider(prov) => {
                s.provider = prov;
                s.go(s.page);
                self.tray.update(s, false)
            }
            Detail(id) => s.go(Page::Detail(id)),
            Switch(id) => s.go(Page::Switch(id)),
            Remove(id) => s.go(Page::Remove(id)),
            Edit(id) => self.edit_start(id),
            SaveNote => {
                if let Page::Input(f) = s.page {
                    let text = self.edit_done();
                    self.state.go(Page::Control(f.tab()));
                    self.state.status = match self.state.control.input(f, text) {
                        Ok(()) => Notice::Saved,
                        Err(e) => Notice::Failed(e),
                    };
                    self.recent = Instant::now();
                } else if let Page::Note(id) = s.page {
                    let text = self.edit_done();
                    self.state.go(Page::Detail(id));
                    self.post(Task::Note(id, text));
                }
            }
            Confirm => match s.page {
                Page::Switch(_) if s.control.busy() || s.control.settings_busy() => {
                    s.status = Notice::Failed(Error::Busy)
                }
                Page::Switch(id) => self.post(Task::Switch(id)),
                Page::Remove(id) => self.post(Task::Remove(id)),
                _ => {}
            },
            Up(id) | Down(id) => self.post(Task::Reorder(id, matches!(a, Down(_)))),
            Refresh => {
                let which = match s.page {
                    Page::Detail(id) => Scope::One(id),
                    Page::Control(Tab::Project) | Page::Choices(_) => {
                        self.action(Action::Operate(Op::Reload));
                        return;
                    }
                    Page::Home => Scope::Provider(p),
                    _ => return,
                };
                if !s.cards.iter().any(|c| which.includes(c)) {
                    return;
                }
                self.post(Task::Refresh(which));
            }
            Current => self.post(Task::Current(p)),
            Login => self.post(Task::Login(p)),
            Import => self.post(Task::Import),
            NextGroup => {
                if let Page::Detail(id) = s.page
                    && let Some(c) = s.get(id)
                {
                    s.group = (s.group + 1) % c.usage.groups.len().max(1)
                }
            }
            TryDemo => {
                if let Ok(path) = std::env::current_exe() {
                    let _ = std::process::Command::new(path).arg("--demo").spawn();
                }
            }
            Floating => {
                if let Some(b) = &self.button {
                    if s.floating
                        && !self.tray.registered()
                        && unsafe { IsWindowVisible(self.hwnd) } == 0
                    {
                        return;
                    }
                    s.floating = !s.floating;
                    b.display(s.floating, true);
                } else {
                    s.status = Notice::Failed(Error::Storage);
                }
            }
            Startup => {
                if !s.demo {
                    match tray::startup(Some(!s.start)) {
                        Ok(on) => s.start = on,
                        Err(e) => s.status = Notice::Failed(e),
                    }
                } else {
                    s.start = !s.start
                }
            }
            Language(_) | Theme(_) | Mask | Poll | Threshold | Tray => {
                let mut prefs = s.prefs;
                match a {
                    Language(locale) => prefs.locale = locale,
                    Theme(n) => prefs.theme = n,
                    Mask => prefs.mask = !prefs.mask,
                    Poll => prefs.poll = !prefs.poll,
                    Threshold => {
                        prefs.low = match prefs.low {
                            0 => 5,
                            5 => 10,
                            10 => 15,
                            15 => 20,
                            20 => 25,
                            _ => 0,
                        }
                    }
                    Tray => prefs.short = !prefs.short,
                    _ => {}
                }
                self.post(Task::Prefs(prefs));
            }
        }
        self.repaint();
    }
    fn key(&mut self, k: u16) {
        match k {
            VK_ESCAPE => self.action(Action::Back),
            VK_F5 if !self.state.busy && self.edit.is_null() => self.action(Action::Refresh),
            VK_TAB | VK_UP | VK_DOWN => {
                let s = &mut self.state;
                let hits = &s.hits;
                if !hits.is_empty() {
                    let prev = hits.iter().position(|h| Some(h.action) == s.focus);
                    let reverse = k == VK_UP || unsafe { GetKeyState(VK_SHIFT as i32) } < 0;
                    let i = if reverse {
                        (prev.unwrap_or(0) + hits.len() - 1) % hits.len()
                    } else {
                        prev.map_or(0, |n| (n + 1) % hits.len())
                    };
                    s.focus = Some(hits[i].action);
                    self.repaint()
                }
            }
            VK_RETURN | VK_SPACE => {
                if let Some(act) = self.state.focus {
                    self.action(act)
                }
            }
            VK_PRIOR | VK_NEXT => self.scroll(if k == VK_PRIOR { -180 } else { 180 }),
            _ => {}
        }
    }
    fn scroll(&mut self, by: i32) {
        let s = &mut self.state;
        s.scroll = (s.scroll + by).clamp(0, s.scroll_max);
        s.focus = None;
        s.over = None;
        self.repaint();
    }
    fn message(&mut self, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let point = |n: i16| (n as f32 / self.scale) as i32;
        let (x, y) = (point(l as i16), point((l >> 16) as i16));
        unsafe {
            match msg {
                WM_PAINT => {
                    let mut ps = PAINTSTRUCT::default();
                    let dc = BeginPaint(self.hwnd, &mut ps);
                    self.state.render(&self.canvas, HEIGHT);
                    self.canvas.blit(dc);
                    EndPaint(self.hwnd, &ps);
                }
                WM_TIMER => self.tick(),
                WM_KEYDOWN => self.key(w as u16),
                WM_MOUSEMOVE => {
                    let target = self.state.at(x, y);
                    SetCursor(LoadCursorW(
                        null_mut(),
                        if target.is_some() {
                            IDC_HAND
                        } else {
                            IDC_ARROW
                        },
                    ));
                    if self.state.over != target {
                        self.state.over = target;
                        let mut req = TRACKMOUSEEVENT {
                            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: self.hwnd,
                            dwHoverTime: 0,
                        };
                        TrackMouseEvent(&mut req);
                        self.repaint();
                    }
                }
                WM_MOUSELEAVE => {
                    self.state.over = None;
                    self.repaint();
                }
                WM_LBUTTONDOWN => {
                    self.state.pressed = self.state.at(x, y);
                    if self.state.pressed.is_none() && y < 58 && (64..=304).contains(&x) {
                        PostMessageW(self.hwnd, WM_NCLBUTTONDOWN, HTCAPTION as usize, 0);
                    } else {
                        SetCapture(self.hwnd);
                    }
                    self.repaint();
                }
                WM_LBUTTONUP => {
                    ReleaseCapture();
                    if let Some(a) = self.state.pressed.take()
                        && self.state.at(x, y) == Some(a)
                    {
                        self.action(a);
                    }
                    self.repaint();
                }
                WM_MOUSEWHEEL => self.scroll(-((w >> 16) as i16 as i32) * 56 / 120),
                WM_CLOSE => self.hide(),
                WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
                    if let Some(b) = &mut self.button {
                        b.redock();
                    }
                    if IsWindowVisible(self.hwnd) != 0 {
                        self.show();
                    }
                }
                TRAY if l as u32 == WM_LBUTTONUP => self.show(),
                TRAY if l as u32 == WM_RBUTTONUP => self.menu(),
                SHOW => self.show(),
                n if n == self.taskbar => {
                    self.tray.update(&self.state, true);
                    if let Some(b) = &mut self.button {
                        b.redock();
                    }
                }
                _ => return None,
            }
        }
        Some(0)
    }
}

unsafe extern "system" fn button_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_ERASEBKGND {
        return 1;
    }
    if msg == WM_MOUSEACTIVATE {
        return MA_NOACTIVATE as isize;
    }
    if msg == WM_CLOSE {
        return 0;
    }
    let response = APP.with(|cell| {
        let mut slot = cell.try_borrow_mut().ok()?;
        let app = slot.as_mut()?;
        match app.button.as_mut()?.message(&app.state, msg, w, l) {
            Event::Click => {
                if unsafe { IsWindowVisible(app.hwnd) } != 0
                    && unsafe { GetForegroundWindow() } == app.hwnd
                    && app.state.page == Page::Home
                {
                    app.hide()
                } else {
                    if !app.state.busy && app.edit.is_null() {
                        app.state.go(Page::Home);
                    }
                    app.show()
                }
            }
            Event::Menu => app.menu(),
            Event::Default => return None,
            Event::Handled => {}
        }
        Some(0)
    });
    response.unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, w, l) })
}
unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_ERASEBKGND {
        return 1;
    }
    if msg == WM_DESTROY {
        unsafe { PostQuitMessage(0) }
        return 0;
    }
    // Reentrant window messages must not alias a mutable Rust reference.
    let response = APP.with(|cell| cell.try_borrow_mut().ok()?.as_mut()?.message(msg, w, l));
    if msg == WM_CLOSE && response.is_none() {
        unsafe {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
        }
        return 0;
    }
    response.unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, w, l) })
}

fn geometry(dock: Option<Dock>) -> (i32, i32, i32, i32, f32) {
    let work = dock.map(|d| d.area).unwrap_or_else(|| {
        let mut cursor = POINT::default();
        unsafe {
            GetCursorPos(&mut cursor);
        }
        Area::near(cursor.x, cursor.y)
    });
    let scale = (work.dpi as f32 / 96.)
        .min((work.b - work.t - 24) as f32 / HEIGHT as f32)
        .min((work.r - work.l - 24) as f32 / WIDTH as f32)
        .max(0.5);
    let (w, h) = (
        (WIDTH as f32 * scale).round() as i32,
        (HEIGHT as f32 * scale).round() as i32,
    );
    let (x, y) = dock
        .map(|d| d.popup(w, h))
        .unwrap_or((work.r - w - 12, work.b - h - 12));
    (x, y, w, h, scale)
}
pub fn run(demo: bool, hidden: bool) -> Result<()> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let class = wide(if demo {
            "Orbit.Profiles.Demo.1"
        } else {
            "Orbit.Profiles.Desktop.1"
        });
        let mutex = CreateMutexW(null(), 0, class.as_ptr());
        if mutex.is_null() {
            return Err(Error::Busy);
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let other = FindWindowW(class.as_ptr(), null());
            if !other.is_null() {
                PostMessageW(other, SHOW, 0, 0);
            }
            CloseHandle(mutex);
            return Ok(());
        }
        // Older builds use a different mutex but the same window title and data directory.
        if !demo && !FindWindowW(null(), wide("Orbit • Codex Profile Hub").as_ptr()).is_null() {
            CloseHandle(mutex);
            MessageBoxW(
                null_mut(),
                wide("Quit the earlier Orbit from the system tray, then open this version.")
                    .as_ptr(),
                wide("Orbit").as_ptr(),
                MB_ICONINFORMATION,
            );
            return Ok(());
        }
        let _runtime = Runtime::start()?;
        let instance = GetModuleHandleW(null());
        let icon = LoadIconW(instance, std::ptr::dangling::<u16>());
        let wc = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            hIcon: icon,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: class.as_ptr(),
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            return Err(Error::Storage);
        }
        let (x, y, w, h, scale) = geometry(None);
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class.as_ptr(),
            wide(if demo {
                "Orbit • Demo"
            } else {
                "Orbit • Codex Profile Hub"
            })
            .as_ptr(),
            WS_POPUP | WS_CLIPCHILDREN,
            x,
            y,
            w,
            h,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            return Err(Error::Storage);
        }
        let corner = 2u32;
        DwmSetWindowAttribute(hwnd, 33, (&corner as *const u32).cast(), 4);
        let r = CreateRoundRectRgn(0, 0, w + 1, h + 1, 28, 28);
        if SetWindowRgn(hwnd, r, 1) == 0 {
            DeleteObject(r);
        }
        let mut state = State::new(demo);
        if !demo {
            state.start = tray::startup(None).unwrap_or(false);
            if let Err(e) = state.control.init() {
                state.status = Notice::Failed(e)
            }
        }
        let button = Button::create(Some(button_proc), &mut state).ok();
        if button.is_none() {
            state.floating = false
        }
        let mut app = App {
            hwnd,
            canvas: Canvas::new(w, h, scale)?,
            state,
            scale,
            worker: (!demo).then(Worker::start),
            tray: Tray::new(hwnd, icon),
            edit: null_mut(),
            font: null_mut(),
            taskbar: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
            next: Instant::now() + Duration::from_secs(300),
            last: 0,
            pending: None,
            quitting: false,
            recent: Instant::now(),
            button,
            last_indicator: None,
            next_retry: Instant::now(),
        };
        app.tray.update(&app.state, false);
        if !demo {
            app.post(Task::Load);
        }
        let visible = !hidden || !app.tray.registered();
        APP.with(|slot| {
            slot.replace(Some(app));
            if let Some(app) = slot.borrow_mut().as_mut() {
                if let Some(b) = &app.button {
                    b.display(app.state.floating, false);
                }
                if visible {
                    app.show()
                }
            }
        });
        SetTimer(hwnd, 1, 140, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.hwnd != hwnd
                && msg.message == WM_KEYDOWN
                && matches!(msg.wParam as u16, VK_ESCAPE | VK_RETURN)
            {
                APP.with(|slot| {
                    if let Some(app) = slot.borrow_mut().as_mut() {
                        app.action(if msg.wParam as u16 == VK_ESCAPE {
                            Action::Back
                        } else {
                            Action::SaveNote
                        });
                    }
                });
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        KillTimer(hwnd, 1);
        APP.with(|slot| {
            if let Some(mut app) = slot.take() {
                app.edit_done();
            }
        });
        DestroyWindow(hwnd);
        CloseHandle(mutex);
    }
    Ok(())
}
