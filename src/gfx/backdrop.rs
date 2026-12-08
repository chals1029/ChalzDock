use std::time::{Duration, Instant};
use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::{GENERIC_READ, RECT};
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Device, ID3D11DeviceContext, ID3D11ShaderResourceView, ID3D11Texture2D,
    D3D11_BIND_SHADER_RESOURCE, D3D11_SUBRESOURCE_DATA, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
    D3D11_USAGE_IMMUTABLE,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_MODE_ROTATION_IDENTITY, DXGI_MODE_ROTATION_UNSPECIFIED,
    DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGIDevice, IDXGIOutput1, IDXGIOutputDuplication, DXGI_ERROR_WAIT_TIMEOUT,
    DXGI_OUTDUPL_FRAME_INFO,
};
use windows::Win32::Graphics::Gdi::{GetSysColor, COLOR_DESKTOP};
use windows::Win32::Graphics::Imaging::{
    GUID_WICPixelFormat32bppBGRA, IWICBitmapSource, IWICImagingFactory, WICBitmapDitherTypeNone,
    WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnLoad,
    WICRect,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, SPI_GETDESKWALLPAPER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};

const RETRY_BACKOFF: Duration = Duration::from_millis(1500);
const MAX_WALLPAPER_W: u32 = 1920;
const MAX_WALLPAPER_H: u32 = 1080;

/// GPU backdrop provider for the HLSL optical Liquid Glass shader.
/// Primary path: zero-CPU-copy DXGI Desktop Duplication (`CopyResource` GPU→GPU).
/// Fallback path: WIC-decoded desktop wallpaper (or studio slate gradient if solid-color).
pub struct BackdropManager {
    dupl: Option<IDXGIOutputDuplication>,
    live_tex: Option<ID3D11Texture2D>,
    live_srv: Option<ID3D11ShaderResourceView>,
    live_tex_w: u32,
    live_tex_h: u32,
    live_tex_fmt: u32,
    live_bounds: RECT,
    has_live_frame: bool,
    retry_after: Option<Instant>,

    wallpaper_tex: Option<ID3D11Texture2D>,
    wallpaper_srv: Option<ID3D11ShaderResourceView>,
    wallpaper_bounds: RECT,
}

impl BackdropManager {
    pub fn new(
        device: &ID3D11Device,
        wic: &IWICImagingFactory,
        mon_bounds: RECT,
    ) -> Self {
        let mut mgr = Self {
            dupl: None,
            live_tex: None,
            live_srv: None,
            live_tex_w: 0,
            live_tex_h: 0,
            live_tex_fmt: 0,
            live_bounds: mon_bounds,
            has_live_frame: false,
            retry_after: None,
            wallpaper_tex: None,
            wallpaper_srv: None,
            wallpaper_bounds: mon_bounds,
        };
        mgr.refresh_wallpaper(device, wic, mon_bounds);
        mgr
    }

    /// Returns the best available GPU shader resource view and its screen-space bounds.
    /// If the target window center lies outside the primary live capture bounds (e.g., dragged
    /// onto a secondary monitor), transparently falls back to the wallpaper texture mapped to
    /// `fallback_bounds`.
    pub fn active_backdrop(
        &self,
        want_live: bool,
        win_center_px: (i32, i32),
        fallback_bounds: RECT,
    ) -> Option<(&ID3D11ShaderResourceView, RECT)> {
        if want_live && self.has_live_frame {
            if let Some(srv) = &self.live_srv {
                let b = self.live_bounds;
                if win_center_px.0 >= b.left
                    && win_center_px.0 < b.right
                    && win_center_px.1 >= b.top
                    && win_center_px.1 < b.bottom
                {
                    return Some((srv, b));
                }
            }
        }
        self.wallpaper_srv.as_ref().map(|srv| {
            let b = if fallback_bounds.right > fallback_bounds.left
                && fallback_bounds.bottom > fallback_bounds.top
            {
                fallback_bounds
            } else {
                self.wallpaper_bounds
            };
            (srv, b)
        })
    }

    /// Releases DXGI OutputDuplication and live capture VRAM when Live Refraction is turned off.
    pub fn release_live(&mut self) {
        self.dupl = None;
        self.live_tex = None;
        self.live_srv = None;
        self.live_tex_w = 0;
        self.live_tex_h = 0;
        self.live_tex_fmt = 0;
        self.has_live_frame = false;
        self.retry_after = None;
    }

    /// Resets live duplication and refreshes wallpaper metrics after display/DPI changes.
    pub fn on_display_changed(
        &mut self,
        device: &ID3D11Device,
        wic: &IWICImagingFactory,
        mon_bounds: RECT,
    ) {
        self.release_live();
        self.live_bounds = mon_bounds;
        self.refresh_wallpaper(device, wic, mon_bounds);
    }

    /// Non-blocking 0ms poll of DXGI Desktop Duplication.
    /// Returns `true` ONLY when a fresh desktop frame was copied on the GPU so callers
    /// avoid repainting when the desktop is idle (~0% GPU).
    pub fn poll_live_frame(
        &mut self,
        device: &ID3D11Device,
        ctx: &ID3D11DeviceContext,
    ) -> bool {
        if self.dupl.is_none() {
            if let Some(until) = self.retry_after {
                if Instant::now() < until {
                    return false;
                }
            }
            if !self.init_duplication(device) {
                self.retry_after = Some(Instant::now() + RETRY_BACKOFF);
                return false;
            }
        }

        let Some(dupl) = self.dupl.clone() else {
            return false;
        };

        let mut frame_info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut desktop_res = None;
        let acquire = unsafe { dupl.AcquireNextFrame(0, &mut frame_info, &mut desktop_res) };

        match acquire {
            Err(err) if err.code() == DXGI_ERROR_WAIT_TIMEOUT => false,
            Err(_) => {
                // Access lost (UAC, lock screen, mode switch, RDP) -> clean fallback + backoff
                self.dupl = None;
                self.has_live_frame = false;
                self.retry_after = Some(Instant::now() + RETRY_BACKOFF);
                false
            }
            Ok(()) => {
                let mut updated = false;
                let has_visual_update = frame_info.LastPresentTime != 0
                    || frame_info.TotalMetadataBufferSize > 0
                    || !self.has_live_frame;

                if has_visual_update {
                    if let Some(res) = desktop_res {
                        if let Ok(src_tex) = res.cast::<ID3D11Texture2D>() {
                            updated = self.copy_live_texture(device, ctx, &src_tex);
                        }
                    }
                }
                unsafe {
                    let _ = dupl.ReleaseFrame();
                }
                updated
            }
        }
    }

    fn init_duplication(&mut self, device: &ID3D11Device) -> bool {
        unsafe {
            let Ok(dxgi_device) = device.cast::<IDXGIDevice>() else {
                return false;
            };
            let Ok(adapter) = dxgi_device.GetAdapter() else {
                return false;
            };

            let mut primary_output = None;
            let mut primary_bounds = self.live_bounds;
            let mut primary_rotated = false;
            let mut idx = 0u32;
            while let Ok(output) = adapter.EnumOutputs(idx) {
                if let Ok(desc) = output.GetDesc() {
                    let r = desc.DesktopCoordinates;
                    if primary_output.is_none() || (r.left == 0 && r.top == 0) {
                        primary_output = Some(output);
                        primary_bounds = r;
                        primary_rotated = desc.Rotation != DXGI_MODE_ROTATION_IDENTITY
                            && desc.Rotation != DXGI_MODE_ROTATION_UNSPECIFIED;
                        if r.left == 0 && r.top == 0 {
                            break;
                        }
                    }
                }
                idx += 1;
            }

            if primary_rotated {
                // Skip unrotated DXGI live capture on rotated portrait outputs;
                // shader cleanly uses screen-share-safe translucent glass shell.
                self.retry_after = Some(Instant::now() + Duration::from_secs(30));
                return false;
            }

            let Some(output) = primary_output else {
                return false;
            };
            let Ok(output1) = output.cast::<IDXGIOutput1>() else {
                return false;
            };
            let Ok(dupl) = output1.DuplicateOutput(device) else {
                return false;
            };

            self.dupl = Some(dupl);
            self.live_bounds = primary_bounds;
            self.retry_after = None;
            true
        }
    }

    fn copy_live_texture(
        &mut self,
        device: &ID3D11Device,
        ctx: &ID3D11DeviceContext,
        src_tex: &ID3D11Texture2D,
    ) -> bool {
        unsafe {
            let mut src_desc = D3D11_TEXTURE2D_DESC::default();
            src_tex.GetDesc(&mut src_desc);
            if src_desc.Width == 0 || src_desc.Height == 0 {
                return false;
            }

            let fmt_raw = src_desc.Format.0 as u32;
            let need_realloc = self.live_tex.is_none()
                || self.live_srv.is_none()
                || self.live_tex_w != src_desc.Width
                || self.live_tex_h != src_desc.Height
                || self.live_tex_fmt != fmt_raw;

            if need_realloc {
                let dst_desc = D3D11_TEXTURE2D_DESC {
                    Width: src_desc.Width,
                    Height: src_desc.Height,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: src_desc.Format,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                    CPUAccessFlags: 0,
                    MiscFlags: 0,
                };
                let mut tex = None;
                if device
                    .CreateTexture2D(&dst_desc, None, Some(&mut tex))
                    .is_err()
                {
                    return false;
                }
                let Some(tex) = tex else {
                    return false;
                };
                let mut srv = None;
                if device
                    .CreateShaderResourceView(&tex, None, Some(&mut srv))
                    .is_err()
                {
                    return false;
                }
                let Some(srv) = srv else {
                    return false;
                };
                self.live_tex = Some(tex);
                self.live_srv = Some(srv);
                self.live_tex_w = src_desc.Width;
                self.live_tex_h = src_desc.Height;
                self.live_tex_fmt = fmt_raw;
            }

            if let Some(dst_tex) = &self.live_tex {
                ctx.CopyResource(dst_tex, src_tex);
                self.has_live_frame = true;
                true
            } else {
                false
            }
        }
    }

    /// Reloads the current desktop wallpaper into a persistent GPU texture (or synthesizes a
    /// solid/gradient fallback matching Windows desktop color so glass never samples black).
    pub fn refresh_wallpaper(
        &mut self,
        device: &ID3D11Device,
        wic: &IWICImagingFactory,
        mon_bounds: RECT,
    ) {
        self.wallpaper_bounds = mon_bounds;
        let mon_w = (mon_bounds.right - mon_bounds.left).max(1) as u32;
        let mon_h = (mon_bounds.bottom - mon_bounds.top).max(1) as u32;

        if let Some((w, h, bgra)) = load_wallpaper_bgra(wic, mon_w, mon_h) {
            if let Some((tex, srv)) = upload_bgra_texture(device, w, h, &bgra) {
                self.wallpaper_tex = Some(tex);
                self.wallpaper_srv = Some(srv);
                return;
            }
        }

        // Solid desktop color / studio slate fallback so glass never renders black
        let (w, h, bgra) = synthesize_desktop_fallback();
        if let Some((tex, srv)) = upload_bgra_texture(device, w, h, &bgra) {
            self.wallpaper_tex = Some(tex);
            self.wallpaper_srv = Some(srv);
        }
    }
}

fn current_wallpaper_path() -> Option<Vec<u16>> {
    let mut buf = vec![0u16; 520];
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            buf.len() as u32,
            Some(buf.as_mut_ptr() as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
    };
    if !ok {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
    if len == 0 {
        return None;
    }
    buf.truncate(len + 1);
    Some(buf)
}

fn load_wallpaper_bgra(
    wic: &IWICImagingFactory,
    mon_w: u32,
    mon_h: u32,
) -> Option<(u32, u32, Vec<u8>)> {
    let wide_path = current_wallpaper_path()?;
    unsafe {
        let decoder = wic
            .CreateDecoderFromFilename(
                PCWSTR(wide_path.as_ptr()),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnLoad,
            )
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let mut src_w = 0u32;
        let mut src_h = 0u32;
        frame.GetSize(&mut src_w, &mut src_h).ok()?;
        if src_w == 0 || src_h == 0 {
            return None;
        }

        // Target monitor aspect ratio capped at 1920x1080 for crisp fill & low VRAM
        let scale_cap = (MAX_WALLPAPER_W as f32 / mon_w as f32)
            .min(MAX_WALLPAPER_H as f32 / mon_h as f32)
            .min(1.0);
        let dst_w = ((mon_w as f32 * scale_cap).round() as u32).max(16);
        let dst_h = ((mon_h as f32 * scale_cap).round() as u32).max(16);

        // Aspect-fill (cover) scaling + center crop matching Windows "Fill" wallpaper fit
        let cover_scale = (dst_w as f32 / src_w as f32).max(dst_h as f32 / src_h as f32);
        let scaled_w = ((src_w as f32 * cover_scale).ceil() as u32).max(dst_w);
        let scaled_h = ((src_h as f32 * cover_scale).ceil() as u32).max(dst_h);

        let scaler = wic.CreateBitmapScaler().ok()?;
        scaler
            .Initialize(&frame, scaled_w, scaled_h, WICBitmapInterpolationModeFant)
            .ok()?;

        let source: IWICBitmapSource = if scaled_w > dst_w || scaled_h > dst_h {
            let clipper = wic.CreateBitmapClipper().ok()?;
            let clip = WICRect {
                X: ((scaled_w - dst_w) / 2) as i32,
                Y: ((scaled_h - dst_h) / 2) as i32,
                Width: dst_w as i32,
                Height: dst_h as i32,
            };
            clipper.Initialize(&scaler, &clip).ok()?;
            clipper.into()
        } else {
            scaler.into()
        };

        let converter = wic.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &source,
                &GUID_WICPixelFormat32bppBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;

        let stride = dst_w.checked_mul(4)?;
        let total = (stride as usize).checked_mul(dst_h as usize)?;
        let mut pixels = vec![0u8; total];
        converter.CopyPixels(std::ptr::null(), stride, &mut pixels).ok()?;
        Some((dst_w, dst_h, pixels))
    }
}

fn synthesize_desktop_fallback() -> (u32, u32, Vec<u8>) {
    let colorref = unsafe { GetSysColor(COLOR_DESKTOP) };
    let base_r = (colorref & 0xFF) as f32;
    let base_g = ((colorref >> 8) & 0xFF) as f32;
    let base_b = ((colorref >> 16) & 0xFF) as f32;

    // If desktop color is pure black, lift slightly into a refined dark slate studio gradient
    let (r0, g0, b0) = if base_r + base_g + base_b < 12.0 {
        (20.0_f32, 28.0_f32, 44.0_f32)
    } else {
        (base_r, base_g, base_b)
    };

    let w = 64u32;
    let h = 64u32;
    let mut data = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let fy = y as f32 / (h - 1) as f32;
        for x in 0..w {
            let fx = x as f32 / (w - 1) as f32;
            let glow = ((1.0 - fy) * 0.65 + (1.0 - fx) * 0.35) * 26.0;
            let b = (b0 + glow * 1.15).clamp(0.0, 255.0) as u8;
            let g = (g0 + glow * 0.95).clamp(0.0, 255.0) as u8;
            let r = (r0 + glow * 0.85).clamp(0.0, 255.0) as u8;
            data.extend_from_slice(&[b, g, r, 255]);
        }
    }
    (w, h, data)
}

fn upload_bgra_texture(
    device: &ID3D11Device,
    width: u32,
    height: u32,
    bgra: &[u8],
) -> Option<(ID3D11Texture2D, ID3D11ShaderResourceView)> {
    unsafe {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_IMMUTABLE,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let init = D3D11_SUBRESOURCE_DATA {
            pSysMem: bgra.as_ptr() as *const _,
            SysMemPitch: width * 4,
            SysMemSlicePitch: 0,
        };
        let mut tex = None;
        device
            .CreateTexture2D(&desc, Some(&init), Some(&mut tex))
            .ok()?;
        let tex = tex?;
        let mut srv = None;
        device
            .CreateShaderResourceView(&tex, None, Some(&mut srv))
            .ok()?;
        let srv = srv?;
        Some((tex, srv))
    }
}
