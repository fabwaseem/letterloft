// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Windows 11 shows its snap layouts only when the pointer is over something that answers
//! `HTMAXBUTTON`. The page cannot answer that, so an invisible child window sits exactly
//! over the drawn maximise button and answers for it. The page still draws every state.
use super::WindowChrome;
use std::sync::OnceLock;
use tauri::{Emitter, Manager, WebviewWindow, WindowEvent};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, TrackMouseEvent};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

pub struct Windows;

/// Sizes in CSS pixels, matching `.window-button` in the title bar.
const BUTTON: f64 = 46.0;
const HEIGHT: f64 = 36.0;

static APP: OnceLock<WebviewWindow> = OnceLock::new();

fn tell(state: &str) {
    if let Some(w) = APP.get() {
        let _ = w.emit("maximize-button", state);
    }
}

unsafe extern "system" fn on_message(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => return LRESULT(HTMAXBUTTON as isize),
        WM_NCMOUSEMOVE => {
            let mut t = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE | TME_NONCLIENT,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            // SAFETY: `t` is a valid structure for the length of the call.
            let _ = unsafe { TrackMouseEvent(&mut t) };
            tell("hover");
            return LRESULT(0);
        }
        WM_NCMOUSELEAVE => {
            tell("idle");
            return LRESULT(0);
        }
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK => {
            tell("pressed");
            return LRESULT(0);
        }
        WM_NCLBUTTONUP => {
            tell("hover");
            if let Some(w) = APP.get() {
                let _ = if w.is_maximized().unwrap_or(false) { w.unmaximize() } else { w.maximize() };
            }
            return LRESULT(0);
        }
        _ => {}
    }
    // SAFETY: the arguments are passed on exactly as Windows gave them.
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

fn place(child: HWND, window: &WebviewWindow) {
    let (Ok(size), Ok(scale)) = (window.inner_size(), window.scale_factor()) else {
        return;
    };
    let width = (BUTTON * scale).round() as i32;
    let x = size.width as i32 - 2 * width;
    // SAFETY: `child` is a window this module created and never destroys itself.
    let _ = unsafe {
        SetWindowPos(child, Some(HWND_TOP), x, 0, width, (HEIGHT * scale).round() as i32, SWP_NOACTIVATE | SWP_SHOWWINDOW)
    };
}

fn create(parent: HWND) -> windows::core::Result<HWND> {
    // SAFETY: plain window creation; the class name and procedure live for the whole process.
    unsafe {
        let instance = GetModuleHandleW(None)?.into();
        let class = WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: instance,
            lpszClassName: w!("LetterloftMaximizeArea"),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        };
        RegisterClassW(&class);
        let child = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_NOREDIRECTIONBITMAP,
            class.lpszClassName,
            w!("Maximize"),
            WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS,
            0,
            0,
            0,
            0,
            Some(parent),
            None,
            Some(instance),
            None,
        )?;
        SetLayeredWindowAttributes(child, COLORREF(0), 255, LWA_ALPHA)?;
        Ok(child)
    }
}

impl WindowChrome for Windows {
    fn attach(window: &WebviewWindow) {
        let Ok(parent) = window.hwnd() else { return };
        let _ = APP.set(window.clone());
        match create(HWND(parent.0)) {
            Ok(child) => {
                place(child, window);
                let raw = child.0 as isize;
                let app = window.app_handle().clone();
                window.on_window_event(move |e| {
                    if matches!(e, WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. })
                        && let Some(w) = app.get_webview_window("main")
                    {
                        place(HWND(raw as *mut _), &w);
                    }
                });
            }
            // The drawn button still works; only the snap menu is missing.
            Err(e) => tracing::warn!("snap layouts are unavailable: {e}"),
        }
    }
}
