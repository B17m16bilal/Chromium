#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#[cfg(not(windows))]
compile_error!("هذه النسخة تعمل على ويندوز فقط (محرك WebView2)");

mod blocker;
mod shield;

use std::{cell::RefCell, rc::Rc};
use tao::{
    dpi::{LogicalPosition, LogicalSize},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    window::WindowBuilder,
};
use wry::{NewWindowResponse, PageLoadEvent, Rect, WebViewBuilder};

const BAR: f64 = 52.0;
const HOME: &str = "https://duckduckgo.com/";

enum Msg {
    Ui(String),
    Url(String),
    Open(String),
}

fn area(y: f64, w: f64, h: f64) -> Rect {
    Rect {
        position: LogicalPosition::new(0.0, y).into(),
        size: LogicalSize::new(w, h).into(),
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
        format!("{HOME}?q={q}")
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let data = std::env::current_exe()?.with_file_name("lists");
    let engine = blocker::load(data);

    let event_loop = EventLoopBuilder::<Msg>::with_user_event().build();
    let window = WindowBuilder::new()
        .with_title("الفهد الوردي")
        .with_inner_size(LogicalSize::new(1200.0, 800.0))
        .build(&event_loop)?;

    let proxy = event_loop.create_proxy();
    let toolbar = Rc::new(
        WebViewBuilder::new()
            .with_html(include_str!("ui.html"))
            .with_bounds(area(0.0, 1200.0, BAR))
            .with_ipc_handler(move |r| {
                let _ = proxy.send_event(Msg::Ui(r.into_body()));
            })
            .build_as_child(&window)?,
    );

    let page = Rc::new(RefCell::new(String::from(HOME)));
    let (top, p1, p2) = (page.clone(), event_loop.create_proxy(), event_loop.create_proxy());
    let content = WebViewBuilder::new()
        .with_bounds(area(BAR, 1200.0, 800.0 - BAR))
        .with_navigation_handler(move |url| {
            *top.borrow_mut() = url;
            true
        })
        .with_on_page_load_handler(move |event, url| {
            if matches!(event, PageLoadEvent::Started) {
                let _ = p1.send_event(Msg::Url(url));
            }
        })
        .with_new_window_req_handler(move |url, _| {
            let _ = p2.send_event(Msg::Open(url));
            NewWindowResponse::Deny
        })
        .build_as_child(&window)?;

    shield::attach(&content, engine, page, toolbar.clone())?;
    content.load_url(HOME)?;

    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(Msg::Ui(m)) => {
                let _ = match m.as_str() {
                    "back" => content.evaluate_script("history.back()"),
                    "fwd" => content.evaluate_script("history.forward()"),
                    "reload" => content.evaluate_script("location.reload()"),
                    _ => match m.strip_prefix("go:") {
                        Some(u) => content.load_url(&to_url(u)),
                        None => Ok(()),
                    },
                };
            }
            Event::UserEvent(Msg::Open(u)) => {
                let _ = content.load_url(&u);
            }
            Event::UserEvent(Msg::Url(u)) => {
                // {:?} يهرب النص ليصبح آمناً داخل جافاسكربت
                let _ = toolbar.evaluate_script(&format!("url.value={u:?}"));
            }
            Event::WindowEvent { event: WindowEvent::Resized(size), .. } => {
                let s = size.to_logical::<f64>(window.scale_factor());
                let _ = toolbar.set_bounds(area(0.0, s.width, BAR));
                let _ = content.set_bounds(area(BAR, s.width, (s.height - BAR).max(0.0)));
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                *flow = ControlFlow::Exit;
            }
            _ => {}
        }
    })
}
