//! Offscreen native vector PDF rendering via macOS `WKWebView`.

#[cfg(target_os = "macos")]
mod macos {
    use std::ffi::{CStr, CString, c_char, c_void};
    use std::slice;
    use std::sync::mpsc::{self, Sender};
    use std::time::Duration;

    type PdfResult = Result<Vec<u8>, String>;

    unsafe extern "C" {
        fn md_render_html_to_pdf(
            html_utf8: *const c_char,
            callback: extern "C" fn(*mut c_void, *const u8, usize, *const c_char),
            ctx: *mut c_void,
        );
    }

    extern "C" fn on_pdf_done(
        ctx: *mut c_void,
        pdf_bytes: *const u8,
        pdf_len: usize,
        error_utf8: *const c_char,
    ) {
        // SAFETY: `ctx` was created from `Box::into_raw(Box::new(tx))` and invoked exactly once.
        let tx = unsafe { Box::from_raw(ctx as *mut Sender<PdfResult>) };
        let res = if !pdf_bytes.is_null() && pdf_len > 0 {
            let bytes = unsafe { slice::from_raw_parts(pdf_bytes, pdf_len) }.to_vec();
            Ok(bytes)
        } else if !error_utf8.is_null() {
            let msg = unsafe { CStr::from_ptr(error_utf8) }
                .to_string_lossy()
                .into_owned();
            Err(msg)
        } else {
            Err("PDF export returned empty output.".to_string())
        };
        let _ = tx.send(res);
    }

    pub fn render_html_to_pdf(html: &str) -> Result<Vec<u8>, String> {
        let c_html = CString::new(html)
            .map_err(|_| "Document contained an unexpected NUL byte.".to_string())?;
        let (tx, rx) = mpsc::channel::<PdfResult>();
        let ctx = Box::into_raw(Box::new(tx)) as *mut c_void;
        // SAFETY: `md_render_html_to_pdf` copies `html_utf8` into `NSString` synchronously
        // before calling `dispatch_async`, so `c_html` can safely drop after return.
        unsafe {
            md_render_html_to_pdf(c_html.as_ptr(), on_pdf_done, ctx);
        }
        rx.recv_timeout(Duration::from_secs(20))
            .map_err(|_| "PDF export timed out.".to_string())?
    }
}

pub fn render_html_to_pdf(html: &str) -> Result<Vec<u8>, String> {
    #[cfg(target_os = "macos")]
    {
        macos::render_html_to_pdf(html)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = html;
        Err("Direct vector PDF export is currently supported on macOS only.".to_string())
    }
}
