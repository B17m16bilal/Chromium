use crate::blocker::should_block;
use adblock::Engine;
use std::{cell::RefCell, rc::Rc};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, WebResourceRequestedEventHandler, take_pwstr};
use windows_core::{HSTRING, PWSTR};
use wry::{WebView, WebViewExtWindows};

fn kind(c: COREWEBVIEW2_WEB_RESOURCE_CONTEXT) -> &'static str {
    match c {
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT => "subdocument",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET => "stylesheet",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE => "image",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA => "media",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT => "font",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT => "script",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST
        | COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH => "xmlhttprequest",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET => "websocket",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING => "ping",
        _ => "other",
    }
}

pub fn attach(
    view: &WebView,
    engine: Engine,
    page: Rc<RefCell<String>>,
    toolbar: Rc<WebView>,
) -> windows_core::Result<()> {
    let core = view.webview();
    let env = view.environment();
    let mut count = 0u64;
    let handler = WebResourceRequestedEventHandler::create(Box::new(move |_, args| unsafe {
        let Some(args) = args else { return Ok(()) };
        let mut raw = PWSTR::null();
        args.Request()?.Uri(&mut raw)?;
        let url = take_pwstr(raw);
        let mut context = COREWEBVIEW2_WEB_RESOURCE_CONTEXT::default();
        args.ResourceContext(&mut context)?;
        let source = page.borrow().clone();
        // الصفحة الرئيسية نفسها لا تُحجب
        if url == source || !should_block(&engine, &url, &source, kind(context)) {
            return Ok(());
        }
        let response = env.CreateWebResourceResponse(None, 403, &HSTRING::from("Blocked"), &HSTRING::new())?;
        args.SetResponse(&response)?;
        count += 1;
        let _ = toolbar.evaluate_script(&format!("n.textContent={count}"));
        Ok(())
    }));
    unsafe {
        core.AddWebResourceRequestedFilter(&HSTRING::from("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?;
        let mut token = 0i64;
        core.add_WebResourceRequested(&handler, &mut token)?;
    }
    Ok(())
}
