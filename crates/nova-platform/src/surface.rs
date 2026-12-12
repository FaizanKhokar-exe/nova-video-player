//! Native video surface. On Windows this is a child HWND placed at the bottom of the main window's z-order and handed
//! to mpv as `wid`; the transparent WebView sits above it. On other platforms the type exists but cannot be created.

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
    use windows_sys::Win32::Graphics::Gdi::{GetStockObject, BLACK_BRUSH};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    pub struct VideoSurface {
        hwnd: HWND,
    }
    // SAFETY: an HWND is just a handle; all calls we make on it are thread-safe Win32 calls.
    unsafe impl Send for VideoSurface {}
    unsafe impl Sync for VideoSurface {}

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    impl VideoSurface {
        /// `parent` is the main window's HWND as an integer (Tauri's `window.hwnd()`).
        pub fn create(parent: isize) -> Result<VideoSurface, String> {
            unsafe {
                let hinst = GetModuleHandleW(null_mut());
                let class_name = wide("NovaVideoSurface");
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    style: 0,
                    lpfnWndProc: Some(DefWindowProcW),
                    cbClsExtra: 0,
                    cbWndExtra: 0,
                    hInstance: hinst,
                    hIcon: null_mut(),
                    hCursor: null_mut(),
                    hbrBackground: GetStockObject(BLACK_BRUSH) as _,
                    lpszMenuName: std::ptr::null(),
                    lpszClassName: class_name.as_ptr(),
                    hIconSm: null_mut(),
                };
                // Registration fails harmlessly with ERROR_CLASS_ALREADY_EXISTS on a second call.
                RegisterClassExW(&wc);
                let parent = parent as HWND;
                let mut r: RECT = std::mem::zeroed();
                GetClientRect(parent, &mut r);
                let hwnd = CreateWindowExW(
                    0,
                    class_name.as_ptr(),
                    wide("Nova video surface").as_ptr(),
                    WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | WS_CLIPCHILDREN,
                    0,
                    0,
                    r.right - r.left,
                    r.bottom - r.top,
                    parent,
                    null_mut(),
                    hinst,
                    null_mut::<c_void>(),
                );
                if hwnd.is_null() {
                    return Err("CreateWindowExW failed for the video surface".into());
                }
                // Keep the surface UNDER the WebView so the transparent UI draws on top of the video.
                SetWindowPos(
                    hwnd,
                    HWND_BOTTOM,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
                Ok(VideoSurface { hwnd })
            }
        }

        /// The value for mpv's `wid` option.
        pub fn wid(&self) -> i64 {
            self.hwnd as isize as i64
        }

        /// Resize to the given client size and make mpv's own child window follow.
        pub fn resize(&self, width: i32, height: i32) {
            unsafe {
                MoveWindow(self.hwnd, 0, 0, width.max(1), height.max(1), 1);
                SetWindowPos(
                    self.hwnd,
                    HWND_BOTTOM,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
                EnumChildWindows(
                    self.hwnd,
                    Some(resize_child),
                    ((width.max(1) as isize) << 32 | height.max(1) as isize) as LPARAM,
                );
            }
        }
    }

    unsafe extern "system" fn resize_child(child: HWND, lparam: LPARAM) -> BOOL {
        let (w, h) = (
            (lparam as isize >> 32) as i32,
            (lparam as isize & 0xffff_ffff) as i32,
        );
        MoveWindow(child, 0, 0, w, h, 1);
        1
    }

    impl Drop for VideoSurface {
        fn drop(&mut self) {
            unsafe {
                DestroyWindow(self.hwnd);
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub struct VideoSurface;
    impl VideoSurface {
        pub fn create(_parent: isize) -> Result<VideoSurface, String> {
            Err("The embedded video surface is only implemented for Windows in this build".into())
        }
        pub fn wid(&self) -> i64 {
            0
        }
        pub fn resize(&self, _w: i32, _h: i32) {}
    }
}

pub use imp::VideoSurface;
