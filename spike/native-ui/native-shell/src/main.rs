mod vnc;

use iced::keyboard::{self, Key};
use iced::mouse;
use iced::widget::{button, canvas, column, container, row, text};
use iced::{Color, Element, Length, Rectangle, Size, Subscription, Task, Theme};
use iced_term::TerminalView;
use std::collections::HashMap;
use std::path::Path;
use std::process::{Child, Command as ProcessCommand, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use vnc::{Control, NetEvent};

fn pad(top: f32, right: f32, bottom: f32, left: f32) -> iced::Padding {
    iced::Padding {
        top,
        right,
        bottom,
        left,
    }
}

const BG_WINDOW: Color = Color::from_rgb8(0x13, 0x13, 0x16);
const BG_BAR: Color = Color::from_rgb8(0x18, 0x18, 0x1b);
const BG_SIDEBAR: Color = Color::from_rgb8(0x1b, 0x1b, 0x1f);
const BG_PANEL: Color = Color::from_rgb8(0x1e, 0x1e, 0x22);
const BG_ELEVATED: Color = Color::from_rgb8(0x26, 0x26, 0x2b);
const TEXT: Color = Color::from_rgb8(0xf2, 0xf2, 0xf4);
const TEXT2: Color = Color::from_rgb8(0xa9, 0xa9, 0xb2);
const SELECTED: Color = Color::from_rgb8(0x24, 0x3d, 0x62);
const OK: Color = Color::from_rgb8(0x32, 0xd5, 0x83);
const VNC_LOCAL_PORT: u16 = 25900;

fn panel_style(color: Color) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style::default().background(color)
}

fn profile() -> String {
    let path = creance_vm::config::config_path();
    Path::new(&path)
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| ".".to_owned())
}

fn instance(profile: &str) -> String {
    creance_vm::vm::instance_name(profile, &creance_vm::vm::environment_dir(profile))
}

fn ssh_args(target: &creance_vm::vm::SshTarget) -> Vec<String> {
    let mut command = ProcessCommand::new("ssh");
    creance_vm::vm::apply_ssh_options(&mut command, target);
    command
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect()
}

fn terminal_settings() -> Result<iced_term::settings::Settings, String> {
    let profile = profile();
    let instance = instance(&profile);
    let target = creance_vm::vm::ssh_target(&profile, &instance)?;
    let mut args = ssh_args(&target);
    args.extend([
        "-o".to_owned(),
        "StrictHostKeyChecking=yes".to_owned(),
        "-tt".to_owned(),
        "127.0.0.1".to_owned(),
        "export TERM=xterm-256color; exec bash -l".to_owned(),
    ]);
    Ok(iced_term::settings::Settings {
        backend: iced_term::settings::BackendSettings {
            program: "ssh".to_owned(),
            args,
            env: HashMap::new(),
            working_directory: None,
        },
        ..Default::default()
    })
}

fn start_vnc(profile: &str) -> Result<(Child, Receiver<NetEvent>, Sender<Control>), String> {
    let instance = instance(profile);
    creance_vm::vm::guest_script(
        profile,
        &instance,
        r#"if [ -x /usr/local/bin/creance-oauth ]; then
  sh /usr/local/bin/creance-oauth start >/dev/null 2>&1
elif [ -x "$HOME/Xvnc-spike" ]; then
  export PATH="$HOME/vncroot/usr/bin:$PATH" LD_LIBRARY_PATH="$HOME/vncroot/usr/lib/aarch64-linux-gnu"
  cp "$HOME/vncroot/usr/bin/xkbcomp" /tmp/xkbcomp 2>/dev/null || true
  if ! pgrep -f Xvnc-spike >/dev/null 2>&1; then
    nohup "$HOME/Xvnc-spike" :99 -geometry 1024x768 -depth 24 -rfbport 5900 -SecurityTypes None -AlwaysShared -desktop spike -fp "$HOME/vncroot/usr/share/fonts/X11/misc" >/tmp/xvnc-spike.log 2>&1 &
    sleep 1
  fi
  if ! pgrep -x xterm >/dev/null 2>&1; then DISPLAY=:99 nohup xterm -geometry 80x24+80+80 >/tmp/xterm-spike.log 2>&1 & fi
fi"#,
    )?;
    let target = creance_vm::vm::ssh_target(profile, &instance)?;
    let mut command = ProcessCommand::new("ssh");
    creance_vm::vm::apply_ssh_options(&mut command, &target);
    command
        .arg("-o")
        .arg("StrictHostKeyChecking=yes")
        .arg("-o")
        .arg("ExitOnForwardFailure=yes")
        .arg("-N")
        .arg("-L")
        .arg(format!("127.0.0.1:{VNC_LOCAL_PORT}:127.0.0.1:5900"))
        .arg("127.0.0.1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let child = command
        .spawn()
        .map_err(|e| format!("ssh VNC forward: {e}"))?;
    let (event_tx, event_rx) = mpsc::channel();
    let (control_tx, control_rx) = mpsc::channel();
    vnc::spawn_client(VNC_LOCAL_PORT, event_tx, control_rx);
    Ok((child, event_rx, control_tx))
}

fn keyboard_event(
    event: iced::event::Event,
    _status: iced::event::Status,
    _window: iced::window::Id,
) -> Option<Message> {
    match event {
        iced::event::Event::Keyboard(event) => Some(Message::Keyboard(event)),
        _ => None,
    }
}

struct VncState {
    status: String,
    forward: Option<Child>,
    control_tx: Option<Sender<Control>>,
    event_rx: Option<Receiver<NetEvent>>,
    width: u16,
    height: u16,
    rgba: Vec<u8>,
    handle: Option<iced::widget::image::Handle>,
    dirty: bool,
}

impl VncState {
    fn start() -> Self {
        let mut state = Self {
            status: "VNC 未连接".to_owned(),
            forward: None,
            control_tx: None,
            event_rx: None,
            width: 0,
            height: 0,
            rgba: Vec::new(),
            handle: None,
            dirty: false,
        };
        match start_vnc(&profile()) {
            Ok((child, rx, tx)) => {
                state.status = "VNC 通道已建立，等待画面".to_owned();
                state.forward = Some(child);
                state.event_rx = Some(rx);
                state.control_tx = Some(tx);
            }
            Err(e) => state.status = format!("VNC 通道失败：{e}"),
        }
        state
    }

    fn send(&self, control: Control) {
        if let Some(tx) = &self.control_tx {
            let _ = tx.send(control);
        }
    }

    fn resize_frame(&mut self, width: u16, height: u16) {
        if width == 0 || height == 0 || width > 8192 || height > 8192 {
            self.status = format!("拒绝非法桌面尺寸 {width}x{height}");
            return;
        }
        let pixels = usize::from(width) * usize::from(height);
        if pixels > 8_294_400 {
            self.status = format!("拒绝过大桌面尺寸 {width}x{height}");
            return;
        }
        self.width = width;
        self.height = height;
        self.rgba = vec![0; pixels * 4];
        self.handle = None;
        self.dirty = true;
    }

    fn apply(&mut self, event: NetEvent) {
        match event {
            NetEvent::Connected {
                name,
                width,
                height,
            } => {
                self.status = format!("已连接：{name} · {width}×{height}");
                self.resize_frame(width, height);
            }
            NetEvent::Resolution { width, height } => {
                self.status = format!("桌面尺寸变更：{width}×{height}");
                self.resize_frame(width, height);
            }
            NetEvent::RawImage(rect, data) => self.apply_raw(rect, &data),
            NetEvent::Copy(dst, src) => self.apply_copy(dst, src),
            NetEvent::Error(e) => self.status = format!("VNC 错误：{e}"),
        }
    }

    fn apply_raw(&mut self, rect: ::vnc::Rect, data: &[u8]) {
        let width = usize::from(self.width);
        let height = usize::from(self.height);
        let rw = usize::from(rect.width);
        let rh = usize::from(rect.height);
        let x = usize::from(rect.x);
        let y = usize::from(rect.y);
        if width == 0 || rw == 0 || rh == 0 || x + rw > width || y + rh > height {
            self.status = "VNC 矩形越界，已丢弃".to_owned();
            return;
        }
        if data.len() != rw * rh * 4 {
            self.status = "VNC 像素长度不符，已丢弃".to_owned();
            return;
        }
        for row in 0..rh {
            let src = row * rw * 4;
            let dst = ((y + row) * width + x) * 4;
            for px in 0..rw {
                let s = src + px * 4;
                let d = dst + px * 4;
                // vnc-rs is configured as BGRA; iced images are RGBA.
                self.rgba[d] = data[s + 2];
                self.rgba[d + 1] = data[s + 1];
                self.rgba[d + 2] = data[s];
                self.rgba[d + 3] = 255;
            }
        }
        self.dirty = true;
    }

    fn apply_copy(&mut self, dst: ::vnc::Rect, src: ::vnc::Rect) {
        let width = usize::from(self.width);
        let height = usize::from(self.height);
        let w = usize::from(dst.width);
        let h = usize::from(dst.height);
        let dx = usize::from(dst.x);
        let dy = usize::from(dst.y);
        let sx = usize::from(src.x);
        let sy = usize::from(src.y);
        if width == 0 || dx + w > width || dy + h > height || sx + w > width || sy + h > height {
            self.status = "VNC CopyRect 越界，已丢弃".to_owned();
            return;
        }
        let row_len = w * 4;
        let mut rows = Vec::with_capacity(h);
        for row in 0..h {
            let start = ((sy + row) * width + sx) * 4;
            rows.push(self.rgba[start..start + row_len].to_vec());
        }
        for (row, bytes) in rows.into_iter().enumerate() {
            let start = ((dy + row) * width + dx) * 4;
            self.rgba[start..start + row_len].copy_from_slice(&bytes);
        }
        self.dirty = true;
    }

    fn refresh_handle(&mut self) {
        if self.dirty && self.width > 0 && self.height > 0 {
            self.handle = Some(iced::widget::image::Handle::from_rgba(
                u32::from(self.width),
                u32::from(self.height),
                self.rgba.clone(),
            ));
            self.dirty = false;
        }
    }
}

impl Drop for VncState {
    fn drop(&mut self) {
        if let Some(tx) = &self.control_tx {
            let _ = tx.send(Control::Shutdown);
        }
        if let Some(child) = &mut self.forward {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TabKind {
    Agent,
    Terminal,
    Desktop,
}

impl TabKind {
    fn title(self) -> &'static str {
        match self {
            Self::Agent => "Claude Code",
            Self::Terminal => "终端",
            Self::Desktop => "桌面",
        }
    }
}

#[derive(Debug, Clone)]
enum Message {
    Terminal(iced_term::Event),
    SelectTab(usize),
    CloseTab(usize),
    Tick,
    VncPointer { x: u16, y: u16, buttons: u8 },
    Keyboard(keyboard::Event),
}

struct App {
    tabs: Vec<TabKind>,
    active: usize,
    terminal: Option<iced_term::Terminal>,
    terminal_error: Option<String>,
    vnc: VncState,
    started: std::time::Instant,
    cjk_injected: bool,
}

impl App {
    fn new() -> (Self, Task<Message>) {
        let (terminal, terminal_error) = match terminal_settings()
            .and_then(|s| iced_term::Terminal::new(0, s).map_err(|e| format!("terminal: {e}")))
        {
            Ok(term) => (Some(term), None),
            Err(e) => (None, Some(e)),
        };
        let focus = terminal
            .as_ref()
            .map(|term| iced::widget::operation::focus(term.widget_id().clone()))
            .unwrap_or_else(Task::none);
        let inject = Task::none();
        let active = if std::env::var_os("NATIVE_SHELL_ACTIVE_DESKTOP").is_some() {
            2
        } else {
            1
        };
        (
            Self {
                tabs: vec![TabKind::Agent, TabKind::Terminal, TabKind::Desktop],
                active,
                terminal,
                terminal_error,
                vnc: VncState::start(),
                started: std::time::Instant::now(),
                cjk_injected: false,
            },
            Task::batch([focus, inject]),
        )
    }

    fn title(&self) -> String {
        "creance native spike".to_owned()
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Terminal(iced_term::Event::BackendCall(_, command)) => {
                if let Some(term) = &mut self.terminal {
                    let _ = term.handle(iced_term::Command::ProxyToBackend(command));
                }
            }
            Message::SelectTab(index) => {
                if index < self.tabs.len() {
                    self.active = index;
                    if self.tabs[index] == TabKind::Terminal {
                        if let Some(term) = &self.terminal {
                            return iced::widget::operation::focus(term.widget_id().clone());
                        }
                    }
                }
            }
            Message::CloseTab(index) => {
                if index < self.tabs.len() && self.tabs.len() > 1 {
                    self.tabs.remove(index);
                    if self.active >= self.tabs.len() {
                        self.active = self.tabs.len() - 1;
                    } else if index < self.active {
                        self.active -= 1;
                    }
                }
            }
            Message::Tick => {
                if !self.cjk_injected
                    && std::env::var_os("NATIVE_SHELL_INJECT_CJK").is_some()
                    && self.started.elapsed() >= std::time::Duration::from_secs(6)
                {
                    self.cjk_injected = true;
                    eprintln!("injecting cjk self-test");
                    if let Some(term) = &mut self.terminal {
                        let _ = term.handle(iced_term::Command::ProxyToBackend(
                            iced_term::BackendCommand::Write({
                                let mut bytes = std::env::var("NATIVE_SHELL_INJECT")
                                    .unwrap_or_else(|_| "printf '汉字汉字 end\\n'".to_owned())
                                    .into_bytes();
                                bytes.push(b'\n');
                                bytes
                            }),
                        ));
                    }
                }
                let events: Vec<NetEvent> = self
                    .vnc
                    .event_rx
                    .as_ref()
                    .map(|rx| rx.try_iter().collect())
                    .unwrap_or_default();
                for event in events {
                    self.vnc.apply(event);
                }
                self.vnc.refresh_handle();
            }
            Message::VncPointer { x, y, buttons } => {
                self.vnc.send(Control::Pointer { x, y, buttons });
            }
            Message::Keyboard(event) => {
                if self.tabs.get(self.active) == Some(&TabKind::Desktop) {
                    let (key, down) = match event {
                        keyboard::Event::KeyPressed { key, .. } => (Some(key), true),
                        keyboard::Event::KeyReleased { key, .. } => (Some(key), false),
                        _ => (None, false),
                    };
                    if let Some(keysym) = key.as_ref().and_then(keysym) {
                        self.vnc.send(Control::Key { keysym, down });
                    }
                }
            }
        }
        Task::none()
    }

    fn subscription(&self) -> Subscription<Message> {
        let terminal = self
            .terminal
            .as_ref()
            .map(|term| term.subscription().map(Message::Terminal))
            .unwrap_or_else(Subscription::none);
        Subscription::batch([
            terminal,
            iced::time::every(std::time::Duration::from_millis(100)).map(|_| Message::Tick),
            iced::event::listen_with(keyboard_event),
        ])
    }

    fn view(&self) -> Element<'_, Message> {
        let activity = container(
            column![
                activity_icon("▣", true),
                activity_icon("□", false),
                activity_icon("◉", false),
                activity_icon("◌", false),
                text("").height(Length::Fill),
                activity_icon("⚙", false),
            ]
            .spacing(8)
            .padding(pad(46.0, 6.0, 8.0, 6.0)),
        )
        .width(48)
        .height(Length::Fill)
        .style(panel_style(BG_BAR));

        let sidebar = container(
            column![
                text("环境").size(15).color(TEXT),
                environment_row("● 主号-US", "已就绪", true),
                environment_row("○ 备用-HK", "已停止", false),
                text("Agent").size(13).color(TEXT2),
                sidebar_row("Claude Code"),
                sidebar_row("终端"),
                sidebar_row("桌面"),
            ]
            .spacing(8)
            .padding(pad(52.0, 12.0, 12.0, 12.0)),
        )
        .width(240)
        .height(Length::Fill)
        .style(panel_style(BG_SIDEBAR));

        let workspace = container(
            column![self.tab_bar(), self.active_content()]
                .width(Length::Fill)
                .height(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .style(panel_style(BG_PANEL));

        let main_row = row![activity, sidebar, workspace]
            .width(Length::Fill)
            .height(Length::Fill);

        let drawer = container(
            row![
                text("▸ 任务 0 · 审批 0 · 日志").size(12).color(TEXT2),
                text("").width(Length::Fill),
                text("底部抽屉（spike 折叠行）").size(12).color(TEXT2),
            ]
            .padding(pad(8.0, 12.0, 0.0, 12.0)),
        )
        .width(Length::Fill)
        .height(36)
        .style(panel_style(BG_BAR));

        let status = container(
            row![
                text("盾 已就绪").size(12).color(OK),
                text("主号-US · 运行中 · 3.2 / 24 GB").size(12).color(TEXT2),
                text("").width(Length::Fill),
                text("出口 US · 12 秒前验证").size(12).color(TEXT2),
                text("身份 MacBook-Pro-4F2A").size(12).color(TEXT2),
                text("安全检查 全部通过").size(12).color(OK),
            ]
            .spacing(18)
            .padding(pad(7.0, 12.0, 0.0, 12.0)),
        )
        .width(Length::Fill)
        .height(30)
        .style(panel_style(BG_BAR));

        container(
            column![main_row, drawer, status]
                .width(Length::Fill)
                .height(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .style(panel_style(BG_WINDOW))
        .into()
    }

    fn tab_bar(&self) -> Element<'_, Message> {
        let mut tabs_row = row![].spacing(2).padding(pad(4.0, 6.0, 0.0, 6.0));
        for (index, tab) in self.tabs.iter().copied().enumerate() {
            let selected = index == self.active;
            let title = text(tab.title())
                .size(13)
                .color(if selected { TEXT } else { TEXT2 });
            let close = button(text("×").size(13).color(TEXT2))
                .on_press(Message::CloseTab(index))
                .padding([2, 5]);
            let body = row![title, close]
                .spacing(8)
                .align_y(iced::Alignment::Center);
            let tab_container = container(body)
                .height(32)
                .padding(pad(4.0, 8.0, 0.0, 8.0))
                .style(panel_style(if selected { BG_PANEL } else { BG_BAR }));
            let clickable = button(tab_container)
                .on_press(Message::SelectTab(index))
                .padding(0)
                .style(move |_theme, _status| button::Style {
                    background: None,
                    text_color: TEXT,
                    border: iced::Border::default(),
                    shadow: iced::Shadow::default(),
                    snap: false,
                });
            tabs_row = tabs_row.push(clickable);
        }
        container(tabs_row.push(text("＋").size(15).color(TEXT2)))
            .height(40)
            .width(Length::Fill)
            .style(panel_style(BG_BAR))
            .into()
    }

    fn active_content(&self) -> Element<'_, Message> {
        match self
            .tabs
            .get(self.active)
            .copied()
            .unwrap_or(TabKind::Terminal)
        {
            TabKind::Terminal => {
                if let Some(term) = &self.terminal {
                    TerminalView::show(term).map(Message::Terminal)
                } else {
                    centered_message(format!(
                        "终端无法启动：{}",
                        self.terminal_error.as_deref().unwrap_or("未知错误")
                    ))
                }
            }
            TabKind::Desktop => self.desktop_view(),
            TabKind::Agent => {
                centered_message("Claude Code 页签占位——spike 只验证壳、终端和桌面".to_owned())
            }
        }
    }

    fn desktop_view(&self) -> Element<'_, Message> {
        let canvas_view = canvas(VncCanvas {
            handle: self.vnc.handle.clone(),
            width: self.vnc.width,
            height: self.vnc.height,
        })
        .width(Length::Fill)
        .height(Length::Fill);
        column![
            container(text(self.vnc.status.clone()).size(12).color(TEXT2))
                .width(Length::Fill)
                .height(24)
                .padding(pad(4.0, 8.0, 0.0, 8.0))
                .style(panel_style(BG_BAR)),
            canvas_view,
        ]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }
}

fn centered_message(message: String) -> Element<'static, Message> {
    container(text(message).size(15).color(TEXT2))
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .into()
}

fn activity_icon(label: &'static str, active: bool) -> Element<'static, Message> {
    container(
        text(label)
            .size(18)
            .color(if active { TEXT } else { TEXT2 }),
    )
    .width(36)
    .height(36)
    .center_x(36)
    .center_y(36)
    .style(panel_style(if active { BG_ELEVATED } else { BG_BAR }))
    .into()
}

fn sidebar_row(label: &'static str) -> Element<'static, Message> {
    container(text(label).size(13).color(TEXT2))
        .width(Length::Fill)
        .height(32)
        .padding(pad(7.0, 8.0, 0.0, 8.0))
        .into()
}

fn environment_row(
    title: &'static str,
    subtitle: &'static str,
    active: bool,
) -> Element<'static, Message> {
    container(
        column![
            text(title)
                .size(13)
                .color(if active { TEXT } else { TEXT2 }),
            text(subtitle).size(12).color(TEXT2),
        ]
        .spacing(2),
    )
    .width(Length::Fill)
    .height(48)
    .padding(pad(6.0, 8.0, 0.0, 8.0))
    .style(panel_style(if active { SELECTED } else { BG_SIDEBAR }))
    .into()
}

struct VncCanvas {
    handle: Option<iced::widget::image::Handle>,
    width: u16,
    height: u16,
}

#[derive(Default)]
struct VncCanvasState {
    buttons: u8,
}

fn vnc_button(button: mouse::Button) -> u8 {
    match button {
        mouse::Button::Left => 1,
        mouse::Button::Middle => 2,
        mouse::Button::Right => 4,
        _ => 0,
    }
}

impl canvas::Program<Message> for VncCanvas {
    type State = VncCanvasState;

    fn update(
        &self,
        state: &mut Self::State,
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        let scale = if self.width > 0 && self.height > 0 {
            (bounds.width / f32::from(self.width))
                .min(bounds.height / f32::from(self.height))
                .max(0.01)
        } else {
            1.0
        };
        let point = cursor.position_in(bounds).map(|p| {
            let x = (p.x / scale).clamp(0.0, f32::from(self.width.saturating_sub(1)));
            let y = (p.y / scale).clamp(0.0, f32::from(self.height.saturating_sub(1)));
            (x as u16, y as u16)
        });
        match event {
            canvas::Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if let Some((x, y)) = point {
                    if cursor.is_over(bounds) {
                        return Some(canvas::Action::publish(Message::VncPointer {
                            x,
                            y,
                            buttons: state.buttons,
                        }));
                    }
                }
                None
            }
            canvas::Event::Mouse(mouse::Event::ButtonPressed(button)) => {
                point.and_then(|(x, y)| {
                    let bit = vnc_button(*button);
                    (bit != 0).then(|| {
                        state.buttons |= bit;
                        canvas::Action::publish(Message::VncPointer {
                            x,
                            y,
                            buttons: state.buttons,
                        })
                        .and_capture()
                    })
                })
            }
            canvas::Event::Mouse(mouse::Event::ButtonReleased(button)) => point.map(|(x, y)| {
                state.buttons &= !vnc_button(*button);
                canvas::Action::publish(Message::VncPointer {
                    x,
                    y,
                    buttons: state.buttons,
                })
                .and_capture()
            }),
            canvas::Event::Keyboard(_) => None,
            _ => None,
        }
    }

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &iced::Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry<iced::Renderer>> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        frame.fill_rectangle(iced::Point::ORIGIN, bounds.size(), Color::BLACK);
        if let (Some(handle), true) = (&self.handle, self.width > 0 && self.height > 0) {
            let scale =
                (bounds.width / f32::from(self.width)).min(bounds.height / f32::from(self.height));
            let size = Size::new(
                f32::from(self.width) * scale,
                f32::from(self.height) * scale,
            );
            frame.draw_image(Rectangle::new(iced::Point::ORIGIN, size), handle);
        } else {
            frame.fill_text(canvas::Text {
                content: "等待 VNC 画面".to_owned(),
                position: iced::Point::new(20.0, 20.0),
                color: TEXT2,
                size: 15.into(),
                ..Default::default()
            });
        }
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        _state: &Self::State,
        _bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        mouse::Interaction::Pointer
    }
}

fn keysym(key: &Key) -> Option<u32> {
    match key {
        Key::Character(value) => value.chars().next().map(|ch| ch as u32),
        Key::Named(named) => Some(match named {
            keyboard::key::Named::Enter => 0xff0d,
            keyboard::key::Named::Backspace => 0xff08,
            keyboard::key::Named::Tab => 0xff09,
            keyboard::key::Named::Escape => 0xff1b,
            keyboard::key::Named::ArrowLeft => 0xff51,
            keyboard::key::Named::ArrowUp => 0xff52,
            keyboard::key::Named::ArrowRight => 0xff53,
            keyboard::key::Named::ArrowDown => 0xff54,
            keyboard::key::Named::Home => 0xff50,
            keyboard::key::Named::End => 0xff57,
            keyboard::key::Named::PageUp => 0xff55,
            keyboard::key::Named::PageDown => 0xff56,
            keyboard::key::Named::Delete => 0xffff,
            keyboard::key::Named::Insert => 0xff63,
            keyboard::key::Named::Shift => 0xffe1,
            keyboard::key::Named::Control => 0xffe3,
            keyboard::key::Named::Alt => 0xffe9,
            keyboard::key::Named::Super => 0xffeb,
            _ => return None,
        }),
        _ => None,
    }
}

fn main() -> iced::Result {
    let mut window = iced::window::Settings::default();
    window.size = Size::new(1280.0, 800.0);
    window.min_size = Some(Size::new(1024.0, 680.0));
    window.platform_specific.title_hidden = true;
    window.platform_specific.titlebar_transparent = true;
    window.platform_specific.fullsize_content_view = true;
    iced::application(App::new, App::update, App::view)
        .title(App::title)
        .subscription(App::subscription)
        .window(window)
        .run()
}
