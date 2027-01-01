#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#[cfg(not(windows))]
compile_error!("هذه النسخة تعمل على ويندوز فقط");

mod blocker;
mod shield;

use std::{borrow::Cow, cell::{Cell, RefCell}, error::Error, rc::Rc};
use tao::{
    dpi::{LogicalPosition, LogicalSize},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    window::{Window, WindowBuilder},
};
use wry::{NewWindowResponse, PageLoadEvent, Rect, WebView, WebViewBuilder, http::Response};

const BAR: f64 = 92.0;
const HOME: &str = "pink://localhost/";

enum Msg {
    Ui(String),
    Url(u32, String),
    Title(u32, String),
    Open(String),
}

struct Tab {
    id: u32,
    view: WebView,
    title: String,
    url: String,
}

struct Shared {
    engine: Rc<adblock::Engine>,
    toolbar: Rc<WebView>,
    count: Rc<Cell<u64>>,
    proxy: EventLoopProxy<Msg>,
}

fn area(window: &Window, y: f64, h: Option<f64>) -> Rect {
    let s = window.inner_size().to_logical::<f64>(window.scale_factor());
    Rect {
        position: LogicalPosition::new(0.0, y).into(),
        size: LogicalSize::new(s.width, h.unwrap_or((s.height - y).max(0.0))).into(),
    }
}

fn to_url(input: &str) -> String {
    let s = input.trim();
    if s.starts_with("http://") || s.starts_with("https://") {
        s.into()
    } else if s.contains('.') && !s.contains(' ') {
        format!("https://{s}")
    } else {
        let q: String = s.bytes().map(|b| format!("%{b:02X}")).collect();
        format!("https://duckduckgo.com/?q={q}")
    }
}

// الصفحة الرئيسية وصورة الخلفية (background.png أو background.jpg بجانب البرنامج)
fn home(path: &str) -> Response<Cow<'static, [u8]>> {
    let (kind, body): (&str, Cow<'static, [u8]>) = if path == "/bg" {
        let exe = std::env::current_exe().unwrap_or_default();
        let image = ["background.png", "background.jpg"]
            .iter()
            .find_map(|n| std::fs::read(exe.with_file_name(n)).ok())
            .unwrap_or_default();
        ("image/*", image.into())
    } else {
        ("text/html; charset=utf-8", include_bytes!("home.html").as_slice().into())
    };
    let mut response = Response::new(body);
    if let Ok(value) = kind.parse() {
        response.headers_mut().insert("content-type", value);
    }
    response
}

fn new_tab(window: &Window, shared: &Shared, id: u32, url: &str) -> Result<Tab, Box<dyn Error>> {
    let page = Rc::new(RefCell::new(url.to_string()));
    let top = page.clone();
    let (p1, p2, p3) = (shared.proxy.clone(), shared.proxy.clone(), shared.proxy.clone());
    let view = WebViewBuilder::new()
        .with_custom_protocol("pink".to_string(), |_, request| home(request.uri().path()))
        .with_bounds(area(window, BAR, None))
        .with_navigation_handler(move |url| {
            *top.borrow_mut() = url;
            true
        })
        .with_on_page_load_handler(move |event, url| {
            if matches!(event, PageLoadEvent::Started) {
                let _ = p1.send_event(Msg::Url(id, url));
            }
        })
        .with_document_title_changed_handler(move |title| {
            let _ = p2.send_event(Msg::Title(id, title));
        })
        .with_new_window_req_handler(move |url, _| {
            let _ = p3.send_event(Msg::Open(url));
            NewWindowResponse::Deny
        })
        .build_as_child(window)?;
    shield::attach(&view, shared.engine.clone(), page, shared.toolbar.clone(), shared.count.clone())?;
    view.load_url(url)?;
    Ok(Tab { id, view, title: "تبويب جديد".into(), url: url.into() })
}

fn render(shared: &Shared, tabs: &[Tab], active: usize) {
    let list: Vec<String> = tabs.iter().map(|t| format!("[{},{:?}]", t.id, t.title)).collect();
    let url = &tabs[active].url;
    let shown = if url.contains("pink.localhost") || url.starts_with("pink:") { "" } else { url };
    let _ = shared.toolbar.evaluate_script(&format!(
        "render([{}],{},{shown:?})",
        list.join(","),
        tabs[active].id
    ));
}

fn main() -> Result<(), Box<dyn Error>> {
    let engine = Rc::new(blocker::load(std::env::current_exe()?.with_file_name("lists")));
    let event_loop = EventLoopBuilder::<Msg>::with_user_event().build();
    let window = WindowBuilder::new()
        .with_title("الفهد الوردي")
        .with_inner_size(LogicalSize::new(1200.0, 800.0))
        .build(&event_loop)?;

    let proxy = event_loop.create_proxy();
    let toolbar = Rc::new(
        WebViewBuilder::new()
            .with_html(include_str!("ui.html"))
            .with_bounds(area(&window, 0.0, Some(BAR)))
            .with_ipc_handler(move |r| {
                let _ = proxy.send_event(Msg::Ui(r.into_body()));
            })
            .build_as_child(&window)?,
    );
    let shared = Shared {
        engine,
        toolbar,
        count: Rc::new(Cell::new(0)),
        proxy: event_loop.create_proxy(),
    };
    let mut tabs = vec![new_tab(&window, &shared, 0, HOME)?];
    let (mut active, mut next) = (0usize, 1u32);

    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        let mut open = None;
        match event {
            Event::UserEvent(Msg::Ui(m)) => {
                let view = &tabs[active].view;
                let (command, arg) = m.split_once(':').unwrap_or((&m, ""));
                let id: Option<u32> = arg.parse().ok();
                match command {
                    "back" => drop(view.evaluate_script("history.back()")),
                    "fwd" => drop(view.evaluate_script("history.forward()")),
                    "reload" => drop(view.evaluate_script("location.reload()")),
                    "home" => drop(view.load_url(HOME)),
                    "go" => drop(view.load_url(&to_url(arg))),
                    "new" => open = Some(HOME.to_string()),
                    "sel" => {
                        if let Some(i) = tabs.iter().position(|t| Some(t.id) == id) {
                            active = i;
                        }
                    }
                    "close" => {
                        if let Some(i) = tabs.iter().position(|t| Some(t.id) == id) {
                            if tabs.len() == 1 {
                                *flow = ControlFlow::Exit;
                                return;
                            }
                            tabs.remove(i);
                            if active > i || active == tabs.len() {
                                active -= 1;
                            }
                        }
                    }
                    // "ready": الشريط جاهز للرسم
                    _ => {}
                }
            }
            Event::UserEvent(Msg::Open(url)) => open = Some(url),
            Event::UserEvent(Msg::Url(id, url)) => {
                if let Some(t) = tabs.iter_mut().find(|t| t.id == id) {
                    t.url = url;
                }
            }
            Event::UserEvent(Msg::Title(id, title)) => {
                if let Some(t) = tabs.iter_mut().find(|t| t.id == id) {
                    t.title = title;
                }
            }
            Event::WindowEvent { event: WindowEvent::Resized(_), .. } => {
                let _ = shared.toolbar.set_bounds(area(&window, 0.0, Some(BAR)));
                for t in &tabs {
                    let _ = t.view.set_bounds(area(&window, BAR, None));
                }
                return;
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                *flow = ControlFlow::Exit;
                return;
            }
            _ => return,
        }
        if let Some(url) = open {
            if let Ok(tab) = new_tab(&window, &shared, next, &url) {
                tabs.push(tab);
                active = tabs.len() - 1;
                next += 1;
            }
        }
        for (i, t) in tabs.iter().enumerate() {
            let _ = t.view.set_visible(i == active);
        }
        render(&shared, &tabs, active);
    })
}
