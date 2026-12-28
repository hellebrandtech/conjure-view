//! conjure: a borderless window Claude can put anywhere, in any shape, to show something.
//!
//! Each command is a short-lived client. It talks over a named pipe to one background
//! process that owns the windows, and starts that process if it is not running.

mod content;
mod devtools;
mod layout;
mod mcp;
mod page;
mod picture;
mod pipe;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::Sender;
use std::time::Duration;

use base64::prelude::{BASE64_STANDARD, Engine};
use serde_json::json;
use tao::dpi::{PhysicalPosition, PhysicalSize};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget};
use tao::platform::windows::{WindowBuilderExtWindows, WindowExtWindows};
use tao::window::{ResizeDirection, Window, WindowBuilder, WindowId};
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_8;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::{INFINITE, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    HWND_NOTOPMOST, HWND_TOPMOST, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos, ShowWindow,
    WM_NCACTIVATE, WM_NCPAINT,
};
use windows::core::{BOOL, Interface};
use wry::{
    NewWindowResponse, PageLoadEvent, PermissionResponse, WebContext, WebView, WebViewBuilder,
    WebViewBuilderExtWindows, WebViewExtWindows,
};

use layout::{Opts, Rect, Shape};

const HELP: &str = "\
conjure show <url|file> [--id NAME] [placement] [--shape S] [--mute] [--shareable]
conjure move  [--id NAME] [placement]
conjure shape <S> [--id NAME]
conjure mute | unmute | close | devtools [--id NAME]
conjure list | monitors | quit
conjure mcp   (serve these commands to an AI app over stdin and stdout)

placement: --monitor N   --size WxH (pixels or percent: 800x600, 50%x100%)
           --at X,Y | center | top | bottom | left | right | top-left | ...
S:         rect | rounded | circle | poly:X,Y,X,Y,...  (percent of the window)
--shareable lets the window appear in screenshots and screen shares (hidden by default).";

pub enum Ev {
    Command { args: Vec<String>, cwd: PathBuf, reply: Sender<String> },
    /// A click on the hover bar.
    Bar { window: WindowId, action: String, world: u64 },
    PictureTaken { window: WindowId, world: u64, worked: bool },
    /// Prepare a hidden window, so that the next one opens at once.
    Warm,
    SessionEnded,
    Exit,
}

struct Shown {
    // Declared before `window` so the webview is dropped first.
    webview: WebView,
    window: Window,
    target: String,
    shape: Shape,
    shareable: bool,
    loading: Rc<Cell<bool>>,
    log: Rc<RefCell<devtools::Log>>,
}

struct App {
    windows: HashMap<String, Shown>,
    spare: Option<Shown>,
    sessions: usize,
    had_session: bool,
    quitting: bool,
    web: WebContext,
    home: PathBuf,
    proxy: EventLoopProxy<Ev>,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None | Some("help" | "--help" | "-h") => println!("{HELP}"),
        Some("serve") => serve(),
        Some("mcp") => mcp::run(),
        Some(_) => {
            let reply = pipe::request(&args).unwrap_or_else(|e| format!("error: {e}"));
            println!("{reply}");
            if reply.starts_with("error:") {
                std::process::exit(1);
            }
        }
    }
}

fn serve() {
    let user = PathBuf::from(std::env::var_os("USERPROFILE").expect("USERPROFILE"));
    let (mut home, old) = (user.join(".conjure"), user.join(".showme"));
    // This was called showme until 0.3. Bring its logins along, or share them while a
    // showme that is still running keeps the folder from moving.
    if !home.exists() && old.exists() && std::fs::rename(&old, &home).is_err() {
        home = old;
    }
    std::fs::create_dir_all(home.join("pages")).expect("create ~/.conjure");

    let events = EventLoopBuilder::<Ev>::with_user_event().build();
    let proxy = events.create_proxy();
    pipe::listen(proxy.clone());

    let web = WebContext::new(Some(home.join("profile")));
    let mut app = App {
        windows: HashMap::new(),
        spare: None,
        sessions: 0,
        had_session: false,
        quitting: false,
        web,
        home,
        proxy,
    };

    events.run(move |event, target, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(Ev::Command { args, cwd, reply }) => {
                if ["cdp", "sm"].contains(&args[0].as_str()) && !app.quitting {
                    let asked = if args[0] == "cdp" { app.cdp(&args, &reply) } else { app.sm(&args, &reply) };
                    if let Err(e) = asked {
                        let _ = reply.send(format!("error: {e}"));
                    }
                    return;
                }
                if app.quitting {
                    return; // no reply, so the client starts a new server
                }
                if args[0] == "quit" {
                    app.quitting = true;
                    app.windows.clear();
                    // Long enough for the reply to get out.
                    app.later(Duration::from_millis(100), Ev::Exit);
                }
                let text = app.run(&args, &cwd, target).unwrap_or_else(|e| format!("error: {e}"));
                let _ = reply.send(text);
            }
            Event::UserEvent(Ev::Bar { window, action, world }) => app.bar(window, &action, world),
            Event::UserEvent(Ev::PictureTaken { window, world, worked }) => app.picture_taken(window, world, worked),
            Event::UserEvent(Ev::Warm) => {
                if app.spare.is_none() && app.sessions > 0 {
                    app.spare = app.make(target).ok();
                }
            }
            Event::UserEvent(Ev::SessionEnded) => app.sessions -= 1,
            Event::UserEvent(Ev::Exit) => std::process::exit(0),
            Event::WindowEvent { window_id, event, .. } => {
                let found = app.windows.iter().find(|(_, s)| s.window.id() == window_id);
                let Some((id, shown)) = found else { return };
                match event {
                    WindowEvent::Resized(size) => {
                        layout::apply_shape(hwnd(&shown.window), &shown.shape, size.width, size.height)
                    }
                    WindowEvent::CloseRequested => {
                        let id = id.clone();
                        app.windows.remove(&id);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        if app.is_done() {
            // At once: a server on its way out must not take another command.
            std::process::exit(0);
        }
    });
}

impl App {
    fn run(
        &mut self,
        args: &[String],
        cwd: &Path,
        target: &EventLoopWindowTarget<Ev>,
    ) -> Result<String, String> {
        let opts = Opts::parse(&args[1..])?;
        let id = opts.id.clone().unwrap_or_else(|| "main".into());
        match args[0].as_str() {
            "show" => self.show(&id, opts, cwd, target),
            "move" => {
                let shown = self.get(&id)?;
                let rect = layout::place(&opts, Some(current(&shown.window)), target)?;
                put(&shown.window, rect);
                raise(&shown.window);
                Ok(format!("moved {id} to {rect}"))
            }
            "shape" => {
                let shape = Shape::parse(opts.arg()?)?;
                let shown = self.get(&id)?;
                let size = shown.window.inner_size();
                layout::apply_shape(hwnd(&shown.window), &shape, size.width, size.height);
                shown.shape = shape;
                Ok(format!("reshaped {id}"))
            }
            "mute" | "unmute" => {
                set_muted(&self.get(&id)?.webview, args[0] == "mute")?;
                Ok(format!("{}d {id}", args[0]))
            }
            "close" => {
                self.get(&id)?;
                self.windows.remove(&id);
                Ok(format!("closed {id}"))
            }
            "list" => {
                let all: Vec<_> = self
                    .windows
                    .iter()
                    .map(|(id, s)| {
                        json!({
                            "id": id,
                            "target": s.target,
                            "url": s.webview.url().unwrap_or_default(),
                            "rect": current(&s.window).to_string(),
                            "muted": is_muted(&s.webview).unwrap_or(false),
                            "shareable": s.shareable,
                        })
                    })
                    .collect();
                Ok(serde_json::to_string_pretty(&all).unwrap())
            }
            "devtools" => {
                let webview = self.get(&id)?.webview.webview();
                unsafe { webview.OpenDevToolsWindow() }.map_err(|e| e.to_string())?;
                Ok(format!("opened the developer tools for {id}"))
            }
            "log" => {
                let shown = self.get(&id)?;
                let mut all = shown.log.borrow().to_json();
                all["loading"] = shown.loading.get().into();
                Ok(all.to_string())
            }
            "loading" => {
                let shown = self.get(&id)?;
                let fetching = shown.log.borrow().is_fetching();
                // "true" and "false" are what a session from before an update understands.
                Ok(if shown.loading.get() { "true" } else if fetching { "data" } else { "false" }.into())
            }
            "hello" => self.join(opts.arg()?),
            "monitors" => Ok(layout::describe_monitors(target)),
            "quit" => Ok("stopped".into()),
            other => Err(format!("unknown command '{other}'\n{HELP}")),
        }
    }

    fn get(&mut self, id: &str) -> Result<&mut Shown, String> {
        self.windows.get_mut(id).ok_or_else(|| format!("no window called '{id}'"))
    }

    fn show(
        &mut self,
        id: &str,
        opts: Opts,
        cwd: &Path,
        target: &EventLoopWindowTarget<Ev>,
    ) -> Result<String, String> {
        let what = opts.arg()?.to_string();
        let url = content::resolve(&what, cwd, &self.home.join("pages"), id)?;
        let shape = opts.shape.as_deref().map(Shape::parse).transpose()?;

        // Reuse the window when there is one; it is much faster than starting a new one.
        let open = self.windows.contains_key(id);
        let now = self.windows.get(id).map(|s| current(&s.window));
        let rect = if open && !opts.places() { now.unwrap() } else { layout::place(&opts, now, target)? };
        let mut shown = match self.windows.remove(id).or_else(|| self.spare.take()) {
            Some(shown) => shown,
            None => self.make(target)?,
        };
        put(&shown.window, rect);
        if let Some(shape) = shape {
            shown.shape = shape;
        }
        layout::apply_shape(hwnd(&shown.window), &shown.shape, rect.w, rect.h);
        shown.window.set_content_protection(!opts.shareable);
        shown.shareable = opts.shareable;
        shown.target = what;
        shown.log.borrow_mut().clear();
        shown.loading.set(true);
        let loaded = set_muted(&shown.webview, opts.mute)
            .and_then(|_| shown.webview.load_url(&url).map_err(|e| e.to_string()));
        if !open {
            // The taskbar shows this, in screen shares too: the name, never the address.
            let name = id.split_once('-').filter(|(s, _)| s.strip_prefix('s').is_some_and(|n| n.parse::<u32>().is_ok()));
            shown.window.set_title(&format!("conjure: {}", name.map_or(id, |(_, name)| name)));
            // tao's own `set_visible` would take the keyboard.
            let _ = unsafe { ShowWindow(hwnd(&shown.window), SW_SHOWNOACTIVATE) };
            // Get the next one ready, once this page has had time to appear.
            self.later(Duration::from_millis(1500), Ev::Warm);
        }
        raise(&shown.window);
        self.windows.insert(id.to_string(), shown);
        loaded?;
        Ok(format!("showing in {id} at {rect}"))
    }

    /// A hidden, empty window.
    fn make(&mut self, target: &EventLoopWindowTarget<Ev>) -> Result<Shown, String> {
        let window = WindowBuilder::new()
            .with_decorations(false)
            .with_undecorated_shadow(false)
            .with_minimizable(false)
            .with_maximizable(false)
            .with_min_inner_size(PhysicalSize::new(layout::SMALLEST, layout::SMALLEST))
            .with_focused(false)
            .with_visible(false)
            .with_inner_size(PhysicalSize::new(800, 600))
            .build(target)
            .map_err(|e| e.to_string())?;
        let _ = unsafe { SetWindowSubclass(hwnd(&window), Some(frameless), 1, 0) };

        let loading = Rc::new(Cell::new(false));
        let (started, finished) = (loading.clone(), loading.clone());
        let webview = WebViewBuilder::new_with_web_context(&mut self.web)
            // wry's own defaults also switch SmartScreen off; these leave it on.
            .with_additional_browser_args(
                "--disable-features=msWebOOUI,msPdfOOUI --autoplay-policy=no-user-gesture-required",
            )
            .with_focused(false)
            .with_devtools(true)
            .with_navigation_handler(move |_| {
                started.set(true);
                true
            })
            .with_on_page_load_handler(move |event, url| {
                if matches!(event, PageLoadEvent::Finished) && url != "about:blank" {
                    finished.set(false);
                }
            })
            .with_permission_handler(|_| PermissionResponse::Deny)
            .with_download_started_handler(|_, _| false)
            .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
            .build(&window)
            .map_err(|e| e.to_string())?;
        let log = Rc::default();
        let (proxy, window_id) = (self.proxy.clone(), window.id());
        devtools::add_bar(&webview.webview(), move |action, world| {
            let _ = proxy.send_event(Ev::Bar { window: window_id, action, world });
        })
        .map_err(|e| e.to_string())?;
        devtools::record(&webview.webview(), &log).map_err(|e| e.to_string())?;
        Ok(Shown {
            webview,
            window,
            target: String::new(),
            shape: Shape::Rounded,
            shareable: false,
            loading,
            log,
        })
    }

    fn later(&self, delay: Duration, event: Ev) {
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            std::thread::sleep(delay);
            let _ = proxy.send_event(event);
        });
    }

    /// Counts an AI session until its process ends.
    fn join(&mut self, pid: &str) -> Result<String, String> {
        let pid = pid.parse().map_err(|_| "bad process id")?;
        let process = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) }.map_err(|e| e.to_string())?;
        let (process, proxy) = (process.0 as usize, self.proxy.clone());
        std::thread::spawn(move || unsafe {
            let process = HANDLE(process as *mut _);
            WaitForSingleObject(process, INFINITE);
            let _ = CloseHandle(process);
            let _ = proxy.send_event(Ev::SessionEnded);
        });
        self.sessions += 1;
        self.had_session = true;
        self.later(Duration::ZERO, Ev::Warm);
        Ok("hello".into())
    }

    /// Nothing is open and every AI session that used this has ended.
    fn is_done(&self) -> bool {
        self.had_session && self.sessions == 0 && self.windows.is_empty()
    }

    /// `cdp <id> <method> <params>`: one call to the debugging protocol.
    fn cdp(&mut self, args: &[String], reply: &Sender<String>) -> Result<(), String> {
        let [_, id, method, params] = args else { return Err("cdp needs an id, a method and params".into()) };
        let webview = self.get(id)?.webview.webview();
        devtools::call(&webview, method, params, Some(reply.clone())).map_err(|e| e.to_string())
    }

    /// `sm <id> <call>`: one call to page.js.
    fn sm(&mut self, args: &[String], reply: &Sender<String>) -> Result<(), String> {
        let [_, id, what] = args else { return Err("sm needs an id and a call".into()) };
        let webview = self.get(id)?.webview.webview();
        devtools::call_sm(&webview, what, reply.clone()).map_err(|e| e.to_string())
    }

    /// Tells the hover bar, in its own world, how the picture went.
    fn picture_taken(&self, window: WindowId, world: u64, worked: bool) {
        let Some(shown) = self.windows.values().find(|s| s.window.id() == window) else { return };
        let script = json!({ "contextId": world, "expression": format!("pictureTaken({worked})") });
        let _ = devtools::call(&shown.webview.webview(), "Runtime.evaluate", &script.to_string(), None);
    }

    fn bar(&mut self, window: WindowId, action: &str, world: u64) {
        let Some((id, shown)) = self.windows.iter().find(|(_, s)| s.window.id() == window) else { return };
        match action {
            "drag" => {
                let _ = shown.window.drag_window();
            }
            "nw" | "ne" | "sw" | "se" => {
                let _ = shown.window.drag_resize_window(match action {
                    "nw" => ResizeDirection::NorthWest,
                    "ne" => ResizeDirection::NorthEast,
                    "sw" => ResizeDirection::SouthWest,
                    _ => ResizeDirection::SouthEast,
                });
            }
            "mute" => {
                let muted = is_muted(&shown.webview).unwrap_or(false);
                let _ = set_muted(&shown.webview, !muted);
            }
            "picture" => {
                let (reply, shot) = std::sync::mpsc::channel();
                let _ = devtools::call(
                    &shown.webview.webview(), "Page.captureScreenshot", r#"{"format":"png"}"#, Some(reply),
                );
                let proxy = self.proxy.clone();
                std::thread::spawn(move || {
                    let png = shot.recv_timeout(Duration::from_secs(10)).ok().and_then(|text| {
                        let shot: serde_json::Value = serde_json::from_str(&text).ok()?;
                        BASE64_STANDARD.decode(shot["data"].as_str()?).ok()
                    });
                    let worked = png.is_some_and(|png| picture::keep(&png).is_ok());
                    let _ = proxy.send_event(Ev::PictureTaken { window, world, worked });
                });
            }
            "close" => {
                let id = id.clone();
                self.windows.remove(&id);
            }
            _ => {}
        }
    }
}

fn hwnd(window: &Window) -> HWND {
    HWND(window.hwnd() as *mut _)
}

fn current(window: &Window) -> Rect {
    let at = window.outer_position().unwrap_or_default();
    let size = window.inner_size();
    Rect { x: at.x, y: at.y, w: size.width, h: size.height }
}

fn put(window: &Window, rect: Rect) {
    window.set_outer_position(PhysicalPosition::new(rect.x, rect.y));
    window.set_inner_size(PhysicalSize::new(rect.w, rect.h));
}

/// Without this, Windows draws an old title bar over a window with a shape each time it gains
/// or loses the keyboard, which shows as it closes.
unsafe extern "system" fn frameless(
    window: HWND, message: u32, w: WPARAM, l: LPARAM, _id: usize, _data: usize,
) -> LRESULT {
    match message {
        WM_NCPAINT => LRESULT(0),
        // -1 means: do not draw the frame.
        WM_NCACTIVATE => unsafe { DefSubclassProc(window, message, w, LPARAM(-1)) },
        _ => unsafe { DefSubclassProc(window, message, w, l) },
    }
}

/// In front of what is there now, without staying there and without taking the keyboard.
/// Windows does not let a program in the background simply ask to be in front, and tao's own
/// `set_always_on_top` would take the keyboard.
fn raise(window: &Window) {
    for place in [HWND_TOPMOST, HWND_NOTOPMOST] {
        let _ = unsafe {
            SetWindowPos(hwnd(window), Some(place), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE)
        };
    }
}

fn audio(webview: &WebView) -> Result<ICoreWebView2_8, String> {
    webview.webview().cast().map_err(|e| e.to_string())
}

fn set_muted(webview: &WebView, muted: bool) -> Result<(), String> {
    unsafe { audio(webview)?.SetIsMuted(muted) }.map_err(|e| e.to_string())
}

fn is_muted(webview: &WebView) -> Result<bool, String> {
    let mut muted = BOOL::default();
    unsafe { audio(webview)?.IsMuted(&mut muted) }.map_err(|e| e.to_string())?;
    Ok(muted.as_bool())
}
