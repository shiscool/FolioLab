//! Windows native window polish & input hooks:
//! 1. Windows 11 DWM rounded corners (`DWMWA_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND`) for all frameless viewports.
//! 2. `WM_CHAR` UTF-16 surrogate pair reassembly via `SetWindowSubclass` so Windows `Win + .` Emoji picker
//!    works natively across every `egui::TextEdit` (working around winit 0.30.13 dropping surrogates split by `WM_KEYUP`).
//! 3. Native Win32 clipboard image (`CF_DIB`) reader so `Ctrl+V` pastes screenshots directly into Markdown editors.

use eframe::egui;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

#[derive(Default)]
struct SurrogateState {
    pending_high: HashMap<isize, u16>,
    assembled_queue: Vec<String>,
    ime_composing: HashSet<isize>,
    ime_enter_suppress_until: Option<Instant>,
    paste_requested: bool,
}

static SURROGATE_STATE: OnceLock<Mutex<SurrogateState>> = OnceLock::new();

fn surrogate_state() -> &'static Mutex<SurrogateState> {
    SURROGATE_STATE.get_or_init(|| Mutex::new(SurrogateState::default()))
}

/// Pure helper (unit-tested on all platforms): feed a UTF-16 code unit from `WM_CHAR`.
/// Returns `Some(char)` ONLY when a high+low surrogate pair completes (ordinary BMP chars return `None`
/// because winit already delivers them intact — guaranteeing zero duplicate characters!).
pub(crate) fn feed_utf16_unit(pending_high: &mut Option<u16>, unit: u16) -> Option<char> {
    if (0xD800..=0xDBFF).contains(&unit) {
        *pending_high = Some(unit);
        None
    } else if (0xDC00..=0xDFFF).contains(&unit) {
        if let Some(high) = pending_high.take() {
            let code_point =
                0x10000 + (((high as u32 - 0xD800) << 10) | (unit as u32 - 0xDC00));
            char::from_u32(code_point)
        } else {
            None
        }
    } else {
        *pending_high = None;
        None
    }
}

/// Pure helper (unit-tested on all platforms): strip spurious `Key::Enter` / `\r` / `\n` events
/// that Windows Microsoft Pinyin IME emits alongside `Ime::Commit` when pressing Enter to commit
/// raw English letters in Chinese input mode.
pub(crate) fn sanitize_ime_enter_events(events: &mut Vec<egui::Event>, ime_active_or_recent: bool) {
    let has_ime_event = events.iter().any(|ev| {
        matches!(
            ev,
            egui::Event::Ime(egui::ImeEvent::Commit(_) | egui::ImeEvent::Preedit(_))
        )
    });
    if !ime_active_or_recent && !has_ime_event {
        return;
    }
    events.retain(|ev| match ev {
        egui::Event::Key {
            key: egui::Key::Enter,
            ..
        } => false,
        egui::Event::Text(s) if s == "\r" || s == "\n" || s == "\r\n" => false,
        _ => true,
    });
}

/// Returns `true` while an OS IME composition session is active (or just finished within 90ms),
/// so modal `Esc` / `Enter` shortcuts never fire mid-composition.
pub(crate) fn is_ime_composing() -> bool {
    let Ok(st) = surrogate_state().lock() else {
        return false;
    };
    !st.ime_composing.is_empty()
        || st
            .ime_enter_suppress_until
            .is_some_and(|until| Instant::now() < until)
}

/// Apply native rounded corners + install `Win + .` surrogate & IME hooks on any newly created FolioLab HWND,
/// flush completed surrogate emojis, and sanitize spurious IME-Enter events before any `TextEdit` runs.
pub(crate) fn sync_window_and_flush_emojis(ctx: &egui::Context) {
    #[cfg(windows)]
    win_impl::hook_current_thread_windows();

    let focused = ctx.input(|i| i.focused);
    if !focused {
        return;
    }
    let (emojis, ime_suppress, paste_requested) = {
        let Ok(mut st) = surrogate_state().lock() else {
            return;
        };
        let suppress = !st.ime_composing.is_empty()
            || st
                .ime_enter_suppress_until
                .is_some_and(|until| Instant::now() < until);
        let emojis = if st.assembled_queue.is_empty() {
            Vec::new()
        } else {
            std::mem::take(&mut st.assembled_queue)
        };
        (emojis, suppress, std::mem::take(&mut st.paste_requested))
    };
    if paste_requested {
        // egui data closures hold the context lock. Resolve all context keys first.
        let id = paste_request_id(ctx);
        let pass = ctx.cumulative_pass_nr();
        ctx.data_mut(|data| data.insert_temp(id, pass));
    }
    ctx.input_mut(|i| {
        sanitize_ime_enter_events(&mut i.events, ime_suppress);
        for s in emojis {
            i.events.push(egui::Event::Text(s));
        }
    });
}

fn paste_request_id(ctx: &egui::Context) -> egui::Id {
    egui::Id::new(("native_image_paste", ctx.viewport_id()))
}

pub(crate) fn image_paste_requested(ctx: &egui::Context) -> bool {
    let id = paste_request_id(ctx);
    ctx.data(|data| data.get_temp::<u64>(id)) == Some(ctx.cumulative_pass_nr())
}

pub(crate) fn consume_image_paste(ctx: &egui::Context) {
    let id = paste_request_id(ctx);
    ctx.data_mut(|data| data.remove::<u64>(id));
    ctx.input_mut(|input| input.events.retain(|event| !matches!(event, egui::Event::Paste(_))));
}

/// Read an image from the OS clipboard (e.g. Win+Shift+S screenshot) and save it as a PNG file
/// inside `media_dir`, returning its saved path. Returns `None` if the clipboard does not hold an image.
pub(crate) fn paste_clipboard_image_to_dir(media_dir: &Path) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        win_impl::read_clipboard_image_and_save(media_dir)
    }
    #[cfg(not(windows))]
    {
        let _ = media_dir;
        None
    }
}

#[cfg(windows)]
mod win_impl {
    use super::{feed_utf16_unit, surrogate_state};
    use std::collections::HashSet;
    use std::path::{Path, PathBuf};
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, Instant};
    use windows_sys::core::BOOL;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
    use windows_sys::Win32::Graphics::Gdi::{BITMAPINFOHEADER, BI_BITFIELDS, BI_RGB};
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    };
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL};
    use windows_sys::Win32::UI::Shell::{
        DefSubclassProc, DragQueryFileW, RemoveWindowSubclass, SetWindowSubclass, HDROP,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumThreadWindows, GetClassNameW, IsWindowVisible, PostMessageW, WM_CHAR,
        WM_IME_COMPOSITION, WM_IME_ENDCOMPOSITION, WM_IME_STARTCOMPOSITION, WM_KEYDOWN,
        WM_KILLFOCUS, WM_NCDESTROY, WM_PAINT,
    };

    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWCP_ROUND: u32 = 2;
    const SUBCLASS_UID: usize = 0xF011_01AB;
    const CF_DIB: u32 = 8;
    const CF_HDROP: u32 = 15;
    const VK_PROCESSKEY: usize = 0xE5;
    const SCANCODE_ENTER: usize = 0x1C;

    struct HookRegistry {
        hooked: HashSet<isize>,
        last_scan: Option<Instant>,
    }

    static HOOK_REG: OnceLock<Mutex<HookRegistry>> = OnceLock::new();

    fn hook_reg() -> &'static Mutex<HookRegistry> {
        HOOK_REG.get_or_init(|| {
            Mutex::new(HookRegistry {
                hooked: HashSet::new(),
                last_scan: None,
            })
        })
    }

    pub(super) fn hook_current_thread_windows() {
        {
            let Ok(mut reg) = hook_reg().lock() else {
                return;
            };
            if let Some(last) = reg.last_scan {
                if last.elapsed() < Duration::from_millis(180) {
                    return;
                }
            }
            reg.last_scan = Some(Instant::now());
        }
        unsafe {
            let tid = GetCurrentThreadId();
            EnumThreadWindows(tid, Some(enum_window_proc), 0);
        }
    }

    unsafe extern "system" fn enum_window_proc(hwnd: HWND, _lparam: LPARAM) -> BOOL {
        if hwnd.is_null() || IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        // Only hook winit top-level viewports ("Window Class"); never subclass OS IME windows,
        // COM file dialogs (#32770), or tooltips, which can deadlock Windows message pumps.
        let mut cls_buf = [0u16; 64];
        let cls_len = GetClassNameW(hwnd, cls_buf.as_mut_ptr(), cls_buf.len() as i32);
        if cls_len <= 0 {
            return 1;
        }
        let cls_name = String::from_utf16_lossy(&cls_buf[..cls_len as usize]);
        if cls_name != "Window Class" {
            return 1;
        }
        let key = hwnd as isize;
        let should_hook = {
            let Ok(mut reg) = hook_reg().lock() else {
                return 1;
            };
            reg.hooked.insert(key)
        };
        if should_hook {
            // 1. Native Windows 11 smooth rounded corners on every frameless viewport
            let pref: u32 = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &pref as *const u32 as *const core::ffi::c_void,
                core::mem::size_of::<u32>() as u32,
            );
            // 2. WM_CHAR surrogate pair hook so Windows `Win + .` emojis never get dropped by winit
            let _ = SetWindowSubclass(hwnd, Some(surrogate_subclass_proc), SUBCLASS_UID, 0);
        }
        1
    }

    unsafe extern "system" fn surrogate_subclass_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        uid_subclass: usize,
        _ref_data: usize,
    ) -> LRESULT {
        let key = hwnd as isize;
        if msg == WM_IME_STARTCOMPOSITION {
            if let Ok(mut st) = surrogate_state().lock() {
                st.ime_composing.insert(key);
            }
        } else if msg == WM_IME_COMPOSITION {
            if let Ok(mut st) = surrogate_state().lock() {
                st.ime_composing.insert(key);
            }
        } else if msg == WM_IME_ENDCOMPOSITION {
            if let Ok(mut st) = surrogate_state().lock() {
                st.ime_composing.remove(&key);
                st.ime_enter_suppress_until = Some(Instant::now() + Duration::from_millis(90));
            }
        } else if msg == WM_KILLFOCUS {
            if let Ok(mut st) = surrogate_state().lock() {
                st.ime_composing.remove(&key);
                st.ime_enter_suppress_until = None;
                st.paste_requested = false;
            }
        } else if msg == WM_KEYDOWN {
            let scancode = ((lparam as usize) >> 16) & 0xFF;
            if let Ok(mut st) = surrogate_state().lock() {
                if scancode == SCANCODE_ENTER
                    && (wparam == VK_PROCESSKEY || st.ime_composing.contains(&key))
                {
                    st.ime_enter_suppress_until = Some(Instant::now() + Duration::from_millis(90));
                }
                if wparam == b'V' as usize && (lparam as usize & (1 << 30)) == 0
                    && GetKeyState(VK_CONTROL as i32) < 0
                {
                    st.paste_requested = true;
                }
            }
        } else if msg == WM_CHAR {
            let unit = (wparam & 0xFFFF) as u16;
            let assembled = {
                if let Ok(mut st) = surrogate_state().lock() {
                    let mut cur = st.pending_high.get(&key).copied();
                    let ch = feed_utf16_unit(&mut cur, unit);
                    match cur {
                        Some(h) => {
                            st.pending_high.insert(key, h);
                        }
                        None => {
                            st.pending_high.remove(&key);
                        }
                    }
                    if let Some(c) = ch {
                        let mut buf = [0u8; 4];
                        let s = c.encode_utf8(&mut buf).to_owned();
                        st.assembled_queue.push(s);
                        true
                    } else {
                        false
                    }
                } else {
                    false
                }
            };
            if assembled {
                // Wake up reactive repaint loop immediately so the emoji renders with 0ms latency
                let _ = PostMessageW(hwnd, WM_PAINT, 0, 0);
            }
        } else if msg == WM_NCDESTROY {
            let _ = RemoveWindowSubclass(hwnd, Some(surrogate_subclass_proc), uid_subclass);
            if let Ok(mut reg) = hook_reg().lock() {
                reg.hooked.remove(&key);
            }
            if let Ok(mut st) = surrogate_state().lock() {
                st.pending_high.remove(&key);
                st.ime_composing.remove(&key);
            }
        }
        DefSubclassProc(hwnd, msg, wparam, lparam)
    }

    pub(super) fn read_clipboard_image_and_save(media_dir: &Path) -> Option<PathBuf> {
        unsafe {
            let has_dib = IsClipboardFormatAvailable(CF_DIB) != 0;
            let has_drop = IsClipboardFormatAvailable(CF_HDROP) != 0;
            if !has_dib && !has_drop {
                return None;
            }
            if OpenClipboard(core::ptr::null_mut()) == 0 {
                return None;
            }
            let result = (|| -> Option<PathBuf> {
                // 1. Prefer copied image files (CF_HDROP) so GIFs / SVGs / PNGs keep original format!
                if has_drop {
                    let hdrop = GetClipboardData(CF_HDROP) as HDROP;
                    if !hdrop.is_null() {
                        let count = DragQueryFileW(hdrop, u32::MAX, core::ptr::null_mut(), 0);
                        for idx in 0..count {
                            let len = DragQueryFileW(hdrop, idx, core::ptr::null_mut(), 0);
                            if len == 0 || len > 4096 {
                                continue;
                            }
                            let mut buf = vec![0u16; len as usize + 1];
                            DragQueryFileW(hdrop, idx, buf.as_mut_ptr(), buf.len() as u32);
                            let path_str = String::from_utf16_lossy(&buf[..len as usize]);
                            let src = PathBuf::from(&path_str);
                            let ext = src
                                .extension()
                                .and_then(|e| e.to_str())
                                .map(|s| s.to_ascii_lowercase())
                                .unwrap_or_default();
                            if src.is_file()
                                && matches!(
                                    ext.as_str(),
                                    "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg"
                                )
                            {
                                let _ = std::fs::create_dir_all(media_dir);
                                let dst = media_dir
                                    .join(format!("paste_{}.{ext}", uuid::Uuid::new_v4()));
                                if std::fs::copy(&src, &dst).is_ok() {
                                    return Some(dst);
                                }
                            }
                        }
                    }
                }
                // 2. Fallback to raw screenshot bitmap (CF_DIB)
                if !has_dib {
                    return None;
                }
                let handle = GetClipboardData(CF_DIB);
                if handle.is_null() {
                    return None;
                }
                let size = GlobalSize(handle);
                if size < core::mem::size_of::<BITMAPINFOHEADER>() {
                    return None;
                }
                let ptr = GlobalLock(handle) as *const u8;
                if ptr.is_null() {
                    return None;
                }
                let bytes = core::slice::from_raw_parts(ptr, size).to_vec();
                GlobalUnlock(handle);

                let rgba = decode_dib_to_rgba(&bytes)?;
                let _ = std::fs::create_dir_all(media_dir);
                let out_path = media_dir.join(format!("paste_{}.png", uuid::Uuid::new_v4()));
                rgba.save(&out_path).ok()?;
                Some(out_path)
            })();
            CloseClipboard();
            result
        }
    }

    fn decode_dib_to_rgba(bytes: &[u8]) -> Option<image::RgbaImage> {
        if bytes.len() < core::mem::size_of::<BITMAPINFOHEADER>() {
            return None;
        }
        let header: BITMAPINFOHEADER =
            unsafe { core::ptr::read_unaligned(bytes.as_ptr() as *const BITMAPINFOHEADER) };
        let header_size = header.biSize as usize;
        if header_size < 40 || header_size > bytes.len() {
            return None;
        }
        let width = header.biWidth;
        let height_raw = header.biHeight;
        if width <= 0 || height_raw == 0 || width > 8192 || height_raw.unsigned_abs() > 8192 {
            return None;
        }
        let w = width as u32;
        let h = height_raw.unsigned_abs();
        let top_down = height_raw < 0;
        let bpp = header.biBitCount;
        let comp = header.biCompression;
        if !matches!(bpp, 24 | 32) || (comp != BI_RGB && comp != BI_BITFIELDS) {
            return None;
        }
        let mask_bytes = if comp == BI_BITFIELDS && header_size == 40 {
            12usize
        } else {
            0usize
        };
        let pixel_offset = header_size + mask_bytes;
        let stride = ((w as usize * (bpp as usize / 8) + 3) / 4) * 4;
        if pixel_offset + stride * h as usize > bytes.len() {
            return None;
        }
        let pixels = &bytes[pixel_offset..];
        let mut img = image::RgbaImage::new(w, h);
        let mut any_non_zero_alpha = false;
        for y in 0..h {
            let src_y = if top_down { y } else { h - 1 - y } as usize;
            let row = &pixels[src_y * stride..];
            for x in 0..w {
                let off = x as usize * (bpp as usize / 8);
                let b = row[off];
                let g = row[off + 1];
                let r = row[off + 2];
                let a = if bpp == 32 {
                    let av = row[off + 3];
                    if av != 0 {
                        any_non_zero_alpha = true;
                    }
                    av
                } else {
                    255
                };
                img.put_pixel(x, y, image::Rgba([r, g, b, a]));
            }
        }
        // Windows screenshots often fill the alpha channel with 0 in BI_RGB 32-bit DIBs.
        if bpp == 32 && !any_non_zero_alpha {
            for p in img.pixels_mut() {
                p.0[3] = 255;
            }
        }
        Some(img)
    }
}

#[cfg(test)]
mod tests {
    use super::{feed_utf16_unit, sanitize_ime_enter_events};
    use eframe::egui;

    #[test]
    fn reassembles_utf16_surrogate_pair_emojis_without_duplicating_bmp() {
        let mut high = None;
        // Normal ASCII & CJK BMP chars return None (handled by winit)
        assert_eq!(feed_utf16_unit(&mut high, 'A' as u16), None);
        assert_eq!(feed_utf16_unit(&mut high, '好' as u16), None);
        assert_eq!(feed_utf16_unit(&mut high, '★' as u16), None);

        // 😀 U+1F600 -> 0xD83D, 0xDE00
        assert_eq!(feed_utf16_unit(&mut high, 0xD83D), None);
        assert_eq!(feed_utf16_unit(&mut high, 0xDE00), Some('😀'));
        assert_eq!(high, None);

        // 🎉 U+1F389 -> 0xD83C, 0xDF89
        assert_eq!(feed_utf16_unit(&mut high, 0xD83C), None);
        assert_eq!(feed_utf16_unit(&mut high, 0xDF89), Some('🎉'));

        // Orphan high surrogate cleared by next BMP char
        assert_eq!(feed_utf16_unit(&mut high, 0xD83D), None);
        assert_eq!(feed_utf16_unit(&mut high, 'x' as u16), None);
        assert_eq!(feed_utf16_unit(&mut high, 0xDE00), None);
    }

    #[test]
    fn ime_enter_sanitizer_strips_spurious_enter_only_during_ime_commit() {
        let enter_ev = egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        // Normal Enter (no IME) must be preserved
        let mut normal = vec![enter_ev.clone()];
        sanitize_ime_enter_events(&mut normal, false);
        assert_eq!(normal.len(), 1);

        // IME Commit + spurious Enter in same frame -> Commit kept, Enter & newline stripped!
        let mut ime_frame = vec![
            egui::Event::Ime(egui::ImeEvent::Commit("hello".into())),
            enter_ev.clone(),
            egui::Event::Text("\n".into()),
        ];
        sanitize_ime_enter_events(&mut ime_frame, false);
        assert_eq!(ime_frame.len(), 1);
        assert!(matches!(
            &ime_frame[0],
            egui::Event::Ime(egui::ImeEvent::Commit(s)) if s == "hello"
        ));

        // Recent IME end suppression window -> Enter stripped, normal text kept
        let mut post_ime = vec![enter_ev, egui::Event::Text("abc".into())];
        sanitize_ime_enter_events(&mut post_ime, true);
        assert_eq!(post_ime.len(), 1);
        assert!(matches!(&post_ime[0], egui::Event::Text(s) if s == "abc"));
    }
}

#[test]
fn native_paste_finishes_without_relocking_context() {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let ctx = egui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            let id = paste_request_id(ctx);
            let pass = ctx.cumulative_pass_nr();
            ctx.data_mut(|data| data.insert_temp(id, pass));
            assert!(image_paste_requested(ctx));
            consume_image_paste(ctx);
            assert!(!image_paste_requested(ctx));
        });
        tx.send(()).unwrap();
    });
    rx.recv_timeout(std::time::Duration::from_secs(2)).expect("paste handler stalled");
}
