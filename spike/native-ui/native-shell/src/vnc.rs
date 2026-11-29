use std::sync::mpsc::{Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};
use tokio::net::TcpStream;
use vnc::{PixelFormat, Rect, VncConnector, VncEncoding, VncEvent, X11Event};

#[derive(Debug, Clone)]
pub enum NetEvent {
    Connected {
        name: String,
        width: u16,
        height: u16,
    },
    Resolution {
        width: u16,
        height: u16,
    },
    RawImage(Rect, Vec<u8>),
    Copy(Rect, Rect),
    Error(String),
}

#[derive(Debug, Clone, Copy)]
pub enum Control {
    Pointer { x: u16, y: u16, buttons: u8 },
    Key { keysym: u32, down: bool },
    Shutdown,
}

pub fn spawn_client(
    port: u16,
    events: Sender<NetEvent>,
    controls: Receiver<Control>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let runtime = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(runtime) => runtime,
            Err(e) => {
                let _ = events.send(NetEvent::Error(format!("tokio runtime: {e}")));
                return;
            }
        };
        runtime.block_on(async move {
            if let Err(e) = run(port, events.clone(), controls).await {
                let _ = events.send(NetEvent::Error(e));
            }
        });
    })
}

async fn connect(port: u16) -> Result<TcpStream, String> {
    let mut last = String::new();
    for _ in 0..40 {
        match TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).await {
            Ok(stream) => return Ok(stream),
            Err(e) => {
                last = e.to_string();
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        }
    }
    Err(format!("cannot connect VNC forward: {last}"))
}

async fn run(
    port: u16,
    events: Sender<NetEvent>,
    controls: Receiver<Control>,
) -> Result<(), String> {
    let mut last_error = String::new();
    let client = loop {
        let tcp = connect(port).await?;
        let attempt = VncConnector::new(tcp)
            .set_auth_method(async { Ok(String::new()) })
            .add_encoding(VncEncoding::Tight)
            .add_encoding(VncEncoding::Zrle)
            .add_encoding(VncEncoding::CopyRect)
            .add_encoding(VncEncoding::Raw)
            .allow_shared(true)
            .set_pixel_format(PixelFormat::bgra())
            .build();
        if let Ok(state) = attempt {
            match state.try_start().await {
                Ok(state) => match state.finish() {
                    Ok(client) => break client,
                    Err(e) => last_error = format!("VNC connect: {e}"),
                },
                Err(e) => last_error = format!("VNC handshake: {e}"),
            }
        }
        let _ = events.send(NetEvent::Error(format!("{last_error}；重试中")));
        tokio::time::sleep(Duration::from_secs(1)).await;
    };

    let mut size_sent = false;
    let mut last_refresh = Instant::now() - Duration::from_secs(1);
    let mut active_until = Instant::now() + Duration::from_secs(2);
    loop {
        while let Ok(control) = controls.try_recv() {
            if matches!(control, Control::Shutdown) {
                let _ = client.close().await;
                return Ok(());
            }
            active_until = Instant::now() + Duration::from_secs(2);
            let input = match control {
                Control::Pointer { x, y, buttons } => {
                    Some(X11Event::PointerEvent((x, y, buttons).into()))
                }
                Control::Key { keysym, down } => Some(X11Event::KeyEvent((keysym, down).into())),
                Control::Shutdown => None,
            };
            if let Some(input) = input {
                let _ = client.input(input).await;
            }
        }

        match client.poll_event().await {
            Ok(Some(event)) => match event {
                VncEvent::SetResolution(screen) => {
                    if !size_sent {
                        size_sent = true;
                        let _ = events.send(NetEvent::Connected {
                            name: client.server_name().to_owned(),
                            width: screen.width,
                            height: screen.height,
                        });
                    } else {
                        let _ = events.send(NetEvent::Resolution {
                            width: screen.width,
                            height: screen.height,
                        });
                    }
                }
                VncEvent::RawImage(rect, data) => {
                    let _ = events.send(NetEvent::RawImage(rect, data));
                }
                VncEvent::Copy(dst, src) => {
                    let _ = events.send(NetEvent::Copy(dst, src));
                }
                VncEvent::Error(e) => {
                    let _ = events.send(NetEvent::Error(e));
                    return Ok(());
                }
                VncEvent::DesktopUpdate(_)
                | VncEvent::SetPixelFormat(_)
                | VncEvent::JpegImage(_, _)
                | VncEvent::SetCursor(_, _)
                | VncEvent::Bell
                | VncEvent::Text(_) => {}
                _ => {}
            },
            Ok(None) => {}
            Err(e) => return Err(format!("VNC event loop: {e}")),
        }

        let active = Instant::now() < active_until;
        let refresh_interval = if active {
            Duration::from_millis(66)
        } else {
            Duration::from_secs(1)
        };
        if last_refresh.elapsed() >= refresh_interval {
            let _ = client.input(X11Event::Refresh).await;
            last_refresh = Instant::now();
        }
        tokio::time::sleep(Duration::from_millis(if active { 8 } else { 50 })).await;
    }
}
