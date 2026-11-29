use windows::core::{w, PCWSTR};
use windows::Win32::Networking::WinHttp::{
    WinHttpAddRequestHeaders, WinHttpCloseHandle, WinHttpConnect, WinHttpCrackUrl, WinHttpOpen,
    WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData,
    WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts, URL_COMPONENTS,
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ADDREQ_FLAG_ADD, WINHTTP_ADDREQ_FLAG_REPLACE,
    WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};

#[derive(Debug)]
pub struct HttpResponse {
    pub status: u32,
    pub body: String,
}

/// Zero-dependency native Windows HTTPS client via WinHTTP (uses OS TLS & proxy automatically).
pub fn request(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
) -> Result<HttpResponse, String> {
    let url_w: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
    let mut host_buf = [0u16; 256];
    let mut path_buf = [0u16; 2048];
    let mut comps = URL_COMPONENTS {
        dwStructSize: std::mem::size_of::<URL_COMPONENTS>() as u32,
        lpszHostName: windows::core::PWSTR(host_buf.as_mut_ptr()),
        dwHostNameLength: host_buf.len() as u32,
        lpszUrlPath: windows::core::PWSTR(path_buf.as_mut_ptr()),
        dwUrlPathLength: path_buf.len() as u32,
        ..Default::default()
    };

    unsafe {
        WinHttpCrackUrl(&url_w[..url_w.len() - 1], 0, &mut comps)
            .map_err(|e| format!("crack url: {e}"))?;

        let host_len = comps.dwHostNameLength as usize;
        let mut host_w = Vec::with_capacity(host_len + 1);
        host_w.extend_from_slice(&host_buf[..host_len]);
        host_w.push(0);

        let path_len = comps.dwUrlPathLength as usize;
        let mut path_w = Vec::with_capacity(path_len + 1);
        path_w.extend_from_slice(&path_buf[..path_len]);
        path_w.push(0);

        let session = WinHttpOpen(
            w!("ChalzDock/1.0"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if session.is_null() {
            return Err("WinHttpOpen failed".into());
        }
        let _ = WinHttpSetTimeouts(session, 10_000, 10_000, 15_000, 15_000);

        let connect = WinHttpConnect(session, PCWSTR(host_w.as_ptr()), comps.nPort, 0);
        if connect.is_null() {
            let _ = WinHttpCloseHandle(session);
            return Err("WinHttpConnect failed".into());
        }

        let method_w: Vec<u16> = method.encode_utf16().chain(std::iter::once(0)).collect();
        let flags = if comps.nPort == 443 || url.starts_with("https://") {
            WINHTTP_FLAG_SECURE
        } else {
            Default::default()
        };
        let req = WinHttpOpenRequest(
            connect,
            PCWSTR(method_w.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            flags,
        );
        if req.is_null() {
            let _ = WinHttpCloseHandle(connect);
            let _ = WinHttpCloseHandle(session);
            return Err("WinHttpOpenRequest failed".into());
        }

        for (k, v) in headers {
            let hdr: Vec<u16> = format!("{k}: {v}\r\n").encode_utf16().collect();
            let _ = WinHttpAddRequestHeaders(
                req,
                &hdr,
                WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
            );
        }

        let (ptr, len) = match body {
            Some(b) => (Some(b.as_ptr() as *const core::ffi::c_void), b.len() as u32),
            None => (None, 0),
        };
        let send_res = WinHttpSendRequest(req, None, ptr, len, len, 0);
        if send_res.is_err() || WinHttpReceiveResponse(req, std::ptr::null_mut()).is_err() {
            let _ = WinHttpCloseHandle(req);
            let _ = WinHttpCloseHandle(connect);
            let _ = WinHttpCloseHandle(session);
            return Err("HTTP send/receive failed".into());
        }

        let mut status: u32 = 0;
        let mut status_sz = std::mem::size_of::<u32>() as u32;
        let _ = WinHttpQueryHeaders(
            req,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status as *mut _ as *mut _),
            &mut status_sz,
            std::ptr::null_mut(),
        );

        let mut bytes = Vec::new();
        loop {
            let mut avail: u32 = 0;
            if WinHttpQueryDataAvailable(req, &mut avail).is_err() || avail == 0 {
                break;
            }
            let chunk_len = avail.min(65536) as usize;
            let mut buf = vec![0u8; chunk_len];
            let mut read: u32 = 0;
            if WinHttpReadData(req, buf.as_mut_ptr() as *mut _, chunk_len as u32, &mut read)
                .is_err()
                || read == 0
            {
                break;
            }
            bytes.extend_from_slice(&buf[..read as usize]);
            if bytes.len() > 2 * 1024 * 1024 {
                break;
            }
        }

        let _ = WinHttpCloseHandle(req);
        let _ = WinHttpCloseHandle(connect);
        let _ = WinHttpCloseHandle(session);

        Ok(HttpResponse {
            status,
            body: String::from_utf8_lossy(&bytes).into_owned(),
        })
    }
}
