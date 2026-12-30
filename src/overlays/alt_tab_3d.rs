use crate::config::AppConfig;
use crate::gfx::dcomp::{
    rect_f, CompositionSurface, FontWeight, GfxContext, GlassComposite, SurfaceRole, TextAlign,
    ThemeTokens,
};
use crate::gfx::spring::Spring;
use crate::shell::icons::RawIcon;
use crate::shell::taskbar::window_class_name;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};
#[cfg(any(test, not(has_precompiled_alt_tab_3d)))]
use windows::core::{s, PCSTR};
use windows::core::{w, Interface, Result, PWSTR, VARIANT};
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::{
    Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Foundation::{BOOL, E_FAIL, HMODULE, HWND, RECT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT,
    D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Bitmap1, ID2D1DeviceContext, ID2D1RenderTarget, ID2D1SolidColorBrush,
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
    D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES,
    D2D1_BITMAP_PROPERTIES1, D2D1_BUFFER_PRECISION_8BPC_UNORM,
    D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED, D2D1_COLOR_SPACE_SRGB,
    D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
    D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
    D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES, D2D1_ROUNDED_RECT, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
#[cfg(any(test, not(has_precompiled_alt_tab_3d)))]
use windows::Win32::Graphics::Direct3D::Fxc::{D3DCompile, D3DCOMPILE_OPTIMIZATION_LEVEL3};
#[cfg(any(test, not(has_precompiled_alt_tab_3d)))]
use windows::Win32::Graphics::Direct3D::ID3DBlob;
use windows::Win32::Graphics::Direct3D::{
    D3D11_SRV_DIMENSION_TEXTURE2D, D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0,
    D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11BlendState, ID3D11Buffer, ID3D11DepthStencilState, ID3D11Device,
    ID3D11Device1, ID3D11DeviceContext, ID3D11DeviceContext1, ID3D11PixelShader,
    ID3D11RasterizerState, ID3D11RenderTargetView, ID3D11SamplerState, ID3D11ShaderResourceView,
    ID3D11Texture2D, ID3D11VertexShader, ID3DDeviceContextState, D3D11_BIND_CONSTANT_BUFFER,
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_BLEND_DESC,
    D3D11_BLEND_INV_SRC1_ALPHA, D3D11_BLEND_INV_SRC1_COLOR, D3D11_BLEND_ONE, D3D11_BLEND_OP_ADD,
    D3D11_BUFFER_DESC, D3D11_COLOR_WRITE_ENABLE_ALL, D3D11_COMPARISON_NEVER,
    D3D11_CPU_ACCESS_READ, D3D11_CPU_ACCESS_WRITE, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_CULL_NONE, D3D11_DEPTH_STENCIL_DESC, D3D11_FILL_SOLID, D3D11_FILTER_MIN_MAG_MIP_LINEAR,
    D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_MAP_WRITE_DISCARD, D3D11_RASTERIZER_DESC,
    D3D11_RENDER_TARGET_BLEND_DESC, D3D11_SAMPLER_DESC, D3D11_SDK_VERSION,
    D3D11_SHADER_RESOURCE_VIEW_DESC, D3D11_SHADER_RESOURCE_VIEW_DESC_0, D3D11_SUBRESOURCE_DATA,
    D3D11_TEX2D_SRV, D3D11_TEXTURE2D_DESC, D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_USAGE_DEFAULT,
    D3D11_USAGE_DYNAMIC, D3D11_USAGE_IMMUTABLE, D3D11_USAGE_STAGING, D3D11_VIEWPORT,
};
use windows::Win32::Graphics::DirectWrite::{
    IDWriteFactory, IDWriteTextFormat, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{IDXGIDevice, IDXGISurface};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleBitmap, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject,
    GdiFlush, GetDC, ReleaseDC, SelectObject, SetBrushOrgEx, SetStretchBltMode, StretchBlt,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HALFTONE, HDC, SRCCOPY,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatJpeg, GUID_WICPixelFormat24bppBGR,
    GUID_WICPixelFormat32bppBGR, GUID_WICPixelFormat32bppBGRA, IWICImagingFactory,
    WICBitmapEncoderNoCache, WICBitmapInterpolationModeFant, WICConvertBitmapSource,
    WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::StructuredStorage::{CreateStreamOnHGlobal, PROPBAG2};
use windows::Win32::System::Com::{
    CoCreateInstance, CLSCTX_INPROC_SERVER, STREAM_SEEK_END, STREAM_SEEK_SET,
};
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowDisplayAffinity, GetWindowRect, GetWindowThreadProcessId, IsHungAppWindow, IsIconic,
    IsWindow, SystemParametersInfoW, WDA_NONE,
    SPI_GETCLIENTAREAANIMATION,
};
pub const MAX_ALT_TAB_CARDS: usize = 16;
#[cfg(test)]
pub const FALLBACK_CARD_W: u32 = 640;
pub const FALLBACK_CARD_H: u32 = 400;

#[cfg(any(test, not(has_precompiled_alt_tab_3d)))]
const ALT_TAB_3D_HLSL: &str = include_str!("../gfx/shaders/alt_tab_3d.hlsl");
#[cfg(has_precompiled_alt_tab_3d)]
const ALT_TAB_3D_VS_CSO: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/alt_tab_3d_vs.cso"));
#[cfg(has_precompiled_alt_tab_3d)]
const ALT_TAB_3D_PS_CSO: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/alt_tab_3d_ps.cso"));
const PW_RENDERFULLCONTENT: u32 = 0x0000_0002;
const MAX_CAPTURE_W: i32 = 1120;
const MAX_CAPTURE_H: i32 = 700;
const MAX_THUMB_W: u32 = 640;
const MAX_THUMB_H: u32 = 400;
/// Largest JPEG kept for one window. Busy screenshots step down in quality until they fit.
const MAX_THUMB_BYTES: usize = 80 * 1024;
/// Hard limit for all kept JPEGs together.
const MAX_THUMB_CACHE_BYTES: usize = 768 * 1024;
const THUMB_QUALITIES: [f32; 4] = [0.78, 0.60, 0.42, 0.25];
const DEFAULT_CARD_ASPECT: f32 = 1.6;
const FOV_Y_RAD: f32 = 0.76; // ~43.5 deg
const CAM_DIST: f32 = 2.68;
const CARD_H_WORLD: f32 = 1.04;
const MIN_CARD_ASPECT: f32 = 1.15;
const MAX_CARD_ASPECT: f32 = 2.2;

// Lengths below are fractions of the card height.
const CARD_RADIUS: f32 = 0.036;
const SHADOW_MARGIN: f32 = 0.20;
/// How far behind their resting depth the cards start when the switcher opens.
const ENTRANCE_DEPTH: f32 = 0.14;
/// How far below its resting place the info pill starts when the switcher opens, in DIPs.
const ENTRANCE_PILL_DROP: f32 = 8.0;
/// Largest spring step. The integrator is only stable for these stiffnesses at short steps, so a
/// slow frame is split instead of being taken in one go.
const MAX_SPRING_STEP: f32 = 1.0 / 120.0;
/// Longest animation step before a session's first frame is on screen.
const FIRST_FRAME_STEP: f32 = 1.0 / 60.0;

#[link(name = "user32")]
extern "system" {
    fn PrintWindow(hwnd: HWND, hdcblt: HDC, nflags: u32) -> BOOL;
}

#[derive(Clone)]
pub struct AltTabWindowEntry {
    pub hwnd: HWND,
    pub title: String,
    pub app_name: String,
    pub exe_path: String,
    pub icon: Option<RawIcon>,
    pub is_iconic: bool,
    /// Size of the kept screenshot that is about to be decoded for this minimized window.
    pub cached_size: Option<(u32, u32)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CardPose3D {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub yaw_rad: f32,
    pub scale: f32,
    pub brightness: f32,
    pub focus: f32,
    pub alpha: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct CardCB {
    mvp: [[f32; 4]; 4],
    params0: [f32; 4],
    params1: [f32; 4],
    params2: [f32; 4],
    params3: [f32; 4],
}

struct CapturedCard {
    hwnd: HWND,
    title: String,
    app_name: String,
    /// Screenshot from the capture worker: live, or the last one kept for a minimized window.
    capture: Option<ID3D11ShaderResourceView>,
    /// Visible fraction `(w, h)` of the screenshot that keeps it undistorted on the card.
    capture_crop: (f32, f32),
    /// Drawn until a screenshot has fully faded in. Windows that never get one keep it.
    placeholder: Option<ID3D11ShaderResourceView>,
    icon_bmp: Option<ID2D1Bitmap1>,
    icon_raw: Option<RawIcon>,
    is_iconic: bool,
    card_aspect: f32,
    /// Screenshot crossfade over the placeholder (`0..1`).
    reveal: Spring,
    hover: Spring,
}

/// Offscreen layer the 3D pass renders into. Direct2D composites it, so raw D3D11 never touches
/// the swapchain backbuffer.
struct SceneTarget {
    width: u32,
    height: u32,
    #[cfg_attr(not(test), allow(dead_code))]
    texture: ID3D11Texture2D,
    rtv: ID3D11RenderTargetView,
    bitmap: ID2D1Bitmap1,
}

/// A private D3D11 pipeline state block, so the 3D pass and Direct2D never see each other's state.
struct IsolatedPipeline {
    ctx1: ID3D11DeviceContext1,
    state: ID3DDeviceContextState,
}

/// Restores Direct2D's pipeline state on drop, including on early returns.
struct PipelineGuard<'a> {
    ctx: &'a ID3D11DeviceContext,
    saved: Option<(&'a ID3D11DeviceContext1, ID3DDeviceContextState)>,
}

pub struct AltTab3DView {
    surface: CompositionSurface,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    cbuf: ID3D11Buffer,
    sampler: ID3D11SamplerState,
    blend_state: ID3D11BlendState,
    raster_state: ID3D11RasterizerState,
    depth_state: ID3D11DepthStencilState,
    scroll_spring: Spring,
    open_fade: Spring,
    selected_idx: usize,
    hovered_idx: Option<usize>,
    cards: Vec<CapturedCard>,
    scene: Option<SceneTarget>,
    /// The last frame really showed the cards. While `false` there is nothing to click.
    scene_ready: bool,
    /// The swapchain still shows a frame of this session.
    presented: bool,
    pipeline: Option<IsolatedPipeline>,
    fmt_title: IDWriteTextFormat,
    fmt_app: IDWriteTextFormat,
    fmt_counter: IDWriteTextFormat,
    fmt_counter_total: IDWriteTextFormat,
    animate: bool,
    last_theme_liquid: Option<bool>,
    last_card_scale: f32,
    last_tilt_deg: f32,
}

// ============================================================================
// Pure 3D Math & Painter's Order
// ============================================================================

/// Left-handed Direct3D perspective projection matrix (`z_ndc` in `[0, 1]`).
pub fn perspective_matrix(fov_y_rad: f32, aspect: f32, near: f32, far: f32) -> [[f32; 4]; 4] {
    let f = 1.0 / (fov_y_rad * 0.5).tan();
    let safe_aspect = aspect.max(0.01);
    let q = far / (far - near);
    [
        [f / safe_aspect, 0.0, 0.0, 0.0],
        [0.0, f, 0.0, 0.0],
        [0.0, 0.0, q, -near * q],
        [0.0, 0.0, 1.0, 0.0],
    ]
}

fn mat4_mul(a: &[[f32; 4]; 4], b: &[[f32; 4]; 4]) -> [[f32; 4]; 4] {
    let mut out = [[0.0f32; 4]; 4];
    for r in 0..4 {
        for c in 0..4 {
            out[r][c] = a[r][0] * b[0][c]
                + a[r][1] * b[1][c]
                + a[r][2] * b[2][c]
                + a[r][3] * b[3][c];
        }
    }
    out
}

fn mat4_mul_vec4(m: &[[f32; 4]; 4], v: [f32; 4]) -> [f32; 4] {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2] + m[0][3] * v[3],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2] + m[1][3] * v[3],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2] + m[2][3] * v[3],
        m[3][0] * v[0] + m[3][1] * v[1] + m[3][2] * v[2] + m[3][3] * v[3],
    ]
}

fn effective_cam_dist(vp_aspect: f32) -> f32 {
    if vp_aspect < 1.15 {
        CAM_DIST * (1.15 / vp_aspect.max(0.35))
    } else {
        CAM_DIST
    }
}

fn build_card_mvp(
    pose: &CardPose3D,
    vp_aspect: f32,
    card_w_world: f32,
    card_h_world: f32,
    y_offset: f32,
) -> [[f32; 4]; 4] {
    let sx = card_w_world * pose.scale;
    let sy = card_h_world * pose.scale;
    let cos_y = pose.yaw_rad.cos();
    let sin_y = pose.yaw_rad.sin();
    let cam_dist = effective_cam_dist(vp_aspect);

    // Model * View (camera at (0, 0, -cam_dist) looking along +Z)
    let mv = [
        [cos_y * sx, 0.0, sin_y, pose.x],
        [0.0, sy, 0.0, pose.y + y_offset],
        [-sin_y * sx, 0.0, cos_y, pose.z + cam_dist],
        [0.0, 0.0, 0.0, 1.0],
    ];
    let proj = perspective_matrix(FOV_Y_RAD, vp_aspect, 0.1, 32.0);
    mat4_mul(&proj, &mv)
}

/// Computes the Curved Cinema Wall 3D pose for a card at `rel_offset = card_idx - scroll_pos`
/// with configurable maximum side-card tilt angle (`0.0..=60.0` degrees).
pub fn card_coverflow_pose_with_tilt(
    rel_offset: f32,
    card_aspect: f32,
    max_yaw_deg: f32,
) -> CardPose3D {
    let abs_rel = rel_offset.abs();
    if abs_rel < 1e-5 {
        return CardPose3D {
            x: 0.0,
            y: 0.10,
            z: 0.0,
            yaw_rad: 0.0,
            scale: 1.0,
            brightness: 1.0,
            focus: 1.0,
            alpha: 1.0,
        };
    }

    let sign = rel_offset.signum();
    // Eased so a card leaves and reaches the focus plane without a velocity jump
    let side_blend = smoothstep01(abs_rel * 1.25);
    let tilt_deg = max_yaw_deg.clamp(0.0, 60.0);
    let max_yaw_rad = tilt_deg.to_radians();
    // Concave inward arc: inner edge closer to camera, outer edge curves smoothly back
    let yaw_rad =
        -sign * max_yaw_rad * side_blend * (0.72 + 0.28 * (abs_rel - 1.0).clamp(0.0, 1.0));

    // Smoothly interpolate spacing across 0° (Flat Glass) -> 24° (Cinema Wall) -> 60° (Deep Flip 3D)
    let (first_mult, space_mult) = if tilt_deg <= 24.0 {
        let t = tilt_deg / 24.0;
        (0.94 + (0.88 - 0.94) * t, 0.62 + (0.54 - 0.62) * t)
    } else {
        let t = (tilt_deg - 24.0) / (60.0 - 24.0);
        (0.88 + (0.72 - 0.88) * t, 0.54 + (0.34 - 0.54) * t)
    };
    let safe_aspect = card_aspect.clamp(1.0, 2.4);
    let first_step = first_mult * safe_aspect;
    let spacing = space_mult * safe_aspect;
    let x = if abs_rel <= 1.0 {
        rel_offset * first_step
    } else {
        sign * (first_step + (abs_rel - 1.0) * spacing)
    };

    let z = side_blend * (0.40 + 0.14 * abs_rel);
    let scale = (1.0 - 0.08 * side_blend - 0.04 * (abs_rel - 1.0).clamp(0.0, 2.0)).max(0.54);
    let brightness = 0.34 + 0.66 * (-0.5 * abs_rel.powf(1.2)).exp();
    let focus = 1.0 - smoothstep01(abs_rel * 2.0);    let alpha = if abs_rel <= 4.2 {
        1.0
    } else {
        (1.0 - (abs_rel - 4.2) / 1.2).clamp(0.0, 1.0)
    };

    CardPose3D {
        x,
        y: 0.10,
        z,
        yaw_rad,
        scale,
        brightness,
        focus,
        alpha,
    }
}

fn smoothstep01(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Advances `spring` in stable sub-steps. Returns `true` while there is a new value to draw, so
/// the exact resting value always reaches the screen before the switcher goes idle.
fn step_spring(spring: &mut Spring, dt: f32) -> bool {
    let before = spring.value;
    let dt = dt.clamp(0.001, 0.05);
    let steps = (dt / MAX_SPRING_STEP).ceil().max(1.0);
    let mut moving = false;
    for _ in 0..steps as u32 {
        moving = spring.step(dt / steps);
    }
    moving || spring.value != before
}

/// Critically damped (~190ms to 95%): quick, retargets mid-flight, never wobbles.
const fn scroll_spring(at: f32) -> Spring {
    Spring::new(at, 620.0, 49.8)
}

/// Critically damped (~160ms to 95%), for the open fade, hover and screenshot crossfade.
const fn fade_spring(at: f32) -> Spring {
    Spring::new(at, 900.0, 60.0)
}

fn client_animations_enabled() -> bool {
    let mut on = BOOL(1);
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut on as *mut BOOL as *mut _),
            Default::default(),
        );
    }
    on.as_bool()
}

/// Computes the Curved Cinema Wall 3D pose for a card at `rel_offset = card_idx - scroll_pos` (24 deg default tilt).
pub fn card_coverflow_pose(rel_offset: f32, card_aspect: f32) -> CardPose3D {
    card_coverflow_pose_with_tilt(rel_offset, card_aspect, 24.0)
}

/// Returns card indices sorted back-to-front (outermost first, focused center last).
pub fn painter_order_indices(count: usize, scroll_pos: f32) -> Vec<usize> {
    let mut indices: Vec<usize> = (0..count).collect();
    indices.sort_by(|&a, &b| {
        let da = (a as f32 - scroll_pos).abs();
        let db = (b as f32 - scroll_pos).abs();
        db.total_cmp(&da).then_with(|| a.cmp(&b))
    });
    indices
}

/// Projects the 4 corners of a tilted 3D card into 2D viewport coordinates.
pub fn project_card_quad(
    pose: &CardPose3D,
    vp_w: f32,
    vp_h: f32,
    card_w_world: f32,
    card_h_world: f32,
) -> [(f32, f32); 4] {
    let safe_w = vp_w.max(1.0);
    let safe_h = vp_h.max(1.0);
    let mvp = build_card_mvp(pose, safe_w / safe_h, card_w_world, card_h_world, 0.0);

    let corners = [
        [-0.5, 0.5, 0.0, 1.0],
        [0.5, 0.5, 0.0, 1.0],
        [0.5, -0.5, 0.0, 1.0],
        [-0.5, -0.5, 0.0, 1.0],
    ];

    let mut out = [(0.0f32, 0.0f32); 4];
    for (i, c) in corners.into_iter().enumerate() {
        let clip = mat4_mul_vec4(&mvp, c);
        let w = clip[3].abs().max(0.001);
        let ndc_x = clip[0] / w;
        let ndc_y = clip[1] / w;
        out[i] = ((ndc_x * 0.5 + 0.5) * safe_w, (0.5 - ndc_y * 0.5) * safe_h);
    }
    out
}

/// Returns true when `pt` lies inside or on the edges of the convex 2D quad `corners`.
pub fn point_in_quad(pt: (f32, f32), corners: [(f32, f32); 4]) -> bool {
    let mut has_pos = false;
    let mut has_neg = false;
    for i in 0..4 {
        let a = corners[i];
        let b = corners[(i + 1) % 4];
        let cross = (b.0 - a.0) * (pt.1 - a.1) - (b.1 - a.1) * (pt.0 - a.0);
        if cross > 0.0 {
            has_pos = true;
        } else if cross < 0.0 {
            has_neg = true;
        }
        if has_pos && has_neg {
            return false;
        }
    }
    true
}

/// Projects the 4 corners of a tilted 3D card into an axis-aligned 2D bounding rect.
pub fn project_card_bounds(
    pose: &CardPose3D,
    vp_w: f32,
    vp_h: f32,
    card_w_world: f32,
    card_h_world: f32,
) -> D2D_RECT_F {
    let quad = project_card_quad(pose, vp_w, vp_h, card_w_world, card_h_world);

    let mut min_x = f32::MAX;
    let mut min_y = f32::MAX;
    let mut max_x = f32::MIN;
    let mut max_y = f32::MIN;

    for (sx, sy) in quad {
        min_x = min_x.min(sx);
        min_y = min_y.min(sy);
        max_x = max_x.max(sx);
        max_y = max_y.max(sy);
    }

    D2D_RECT_F {
        left: min_x,
        top: min_y,
        right: max_x,
        bottom: max_y,
    }
}

// ============================================================================
// D3D11 Shader Compilation & Window Capture
// ============================================================================

#[cfg(any(test, not(has_precompiled_alt_tab_3d)))]
unsafe fn compile_shader(source: &str, entry: PCSTR, target: PCSTR) -> Result<ID3DBlob> {
    let mut code = None;
    let mut _errors = None;
    D3DCompile(
        source.as_ptr() as *const _,
        source.len(),
        PCSTR::null(),
        None,
        None,
        entry,
        target,
        D3DCOMPILE_OPTIMIZATION_LEVEL3,
        0,
        &mut code,
        Some(&mut _errors),
    )?;
    Ok(code.unwrap())
}

fn extract_icon_dominant_color(icon: Option<&RawIcon>) -> (f32, f32, f32) {
    let Some(ic) = icon else {
        return (0.70, 0.74, 0.82);
    };
    let mut sum_r = 0.0_f64;
    let mut sum_g = 0.0_f64;
    let mut sum_b = 0.0_f64;
    let mut total_w = 0.0_f64;
    for px in ic.bgra.as_chunks::<4>().0 {
        let a = px[3] as f64 / 255.0;
        if a < 0.25 {
            continue;
        }
        // Un-premultiply
        let b = (px[0] as f64 / 255.0 / a).clamp(0.0, 1.0);
        let g = (px[1] as f64 / 255.0 / a).clamp(0.0, 1.0);
        let r = (px[2] as f64 / 255.0 / a).clamp(0.0, 1.0);
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        let sat = max_c - min_c;
        // Prefer chromatic pixels over pure dark/white background pixels
        if max_c < 0.14 {
            continue;
        }
        let weight = a * (0.25 + sat * 2.5);
        sum_r += r * weight;
        sum_g += g * weight;
        sum_b += b * weight;
        total_w += weight;
    }
    if total_w <= 1e-3 {
        return (0.70, 0.74, 0.82);
    }
    (
        (sum_r / total_w) as f32,
        (sum_g / total_w) as f32,
        (sum_b / total_w) as f32,
    )
}

unsafe fn create_fallback_text_formats(
    dwrite: &IDWriteFactory,
) -> Result<(IDWriteTextFormat, IDWriteTextFormat)> {
    let make = |size: f32, weight: DWRITE_FONT_WEIGHT| -> Result<IDWriteTextFormat> {
        let fmt = dwrite.CreateTextFormat(
            w!("Segoe UI Variable Display"),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!("en-US"),
        )?;
        fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
        fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        let trimming = DWRITE_TRIMMING {
            granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
            delimiter: 0,
            delimiterCount: 0,
        };
        let ellipsis = dwrite.CreateEllipsisTrimmingSign(&fmt)?;
        fmt.SetTrimming(&trimming, &ellipsis)?;
        Ok(fmt)
    };
    Ok((
        make(26.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
        make(15.0, DWRITE_FONT_WEIGHT_NORMAL)?,
    ))
}

/// What a card shows while there is no screenshot: minimized, protected or still capturing.
struct FallbackCard<'a> {
    app_name: &'a str,
    subtitle: &'a str,
    icon: Option<&'a RawIcon>,
    is_iconic: bool,
    is_liquid_glass: bool,
}

fn gray_a(level: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: level,
        g: level,
        b: level,
        a,
    }
}

fn rgb(r: f32, g: f32, b: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a: 1.0 }
}

fn gradient(from: D2D1_COLOR_F, to: D2D1_COLOR_F) -> [D2D1_GRADIENT_STOP; 2] {
    [
        D2D1_GRADIENT_STOP {
            position: 0.0,
            color: from,
        },
        D2D1_GRADIENT_STOP {
            position: 1.0,
            color: to,
        },
    ]
}

/// Draws an opaque fallback card into `rt`, laid out in DIPs for a `FALLBACK_CARD_H`-tall card of
/// any width. The caller owns `BeginDraw` / `EndDraw`.
unsafe fn draw_fallback_card(
    rt: &ID2D1RenderTarget,
    fmt_app: &IDWriteTextFormat,
    fmt_sub: &IDWriteTextFormat,
    card: &FallbackCard<'_>,
    width: f32,
) -> Result<()> {
    let liquid = card.is_liquid_glass;
    let height = FALLBACK_CARD_H as f32;
    let cx = width * 0.5;
    let full = rect_f(0.0, 0.0, width, height);

    let vertical = |from: D2D1_COLOR_F, to: D2D1_COLOR_F, y0: f32, y1: f32| {
        let stops = rt.CreateGradientStopCollection(
            &gradient(from, to),
            D2D1_GAMMA_2_2,
            D2D1_EXTEND_MODE_CLAMP,
        )?;
        rt.CreateLinearGradientBrush(
            &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F { x: 0.0, y: y0 },
                endPoint: D2D_POINT_2F { x: 0.0, y: y1 },
            },
            None,
            &stops,
        )
    };
    let solid = |color: D2D1_COLOR_F| -> Result<ID2D1SolidColorBrush> {
        rt.CreateSolidColorBrush(&color, None)
    };

    // 1) Opaque body, so neighbouring cards never show through
    let (top, bottom) = if liquid {
        (rgb(0.150, 0.175, 0.235), rgb(0.078, 0.094, 0.135))
    } else {
        (rgb(0.098, 0.102, 0.118), rgb(0.055, 0.058, 0.068))
    };
    rt.FillRectangle(&full, &vertical(top, bottom, 0.0, height)?);

    // 2) Ambient tint from the app icon, spread wide enough that it reads as light, not a disc
    const WELL: f32 = 100.0;
    let well_y = 100.0;
    let icon_cy = well_y + WELL * 0.5;
    let (r, g, b) = extract_icon_dominant_color(card.icon);
    let tint = |a: f32| D2D1_COLOR_F { r, g, b, a };
    let tint_stops = rt.CreateGradientStopCollection(
        &gradient(tint(if liquid { 0.20 } else { 0.15 }), tint(0.0)),
        D2D1_GAMMA_2_2,
        D2D1_EXTEND_MODE_CLAMP,
    )?;
    let tint_brush = rt.CreateRadialGradientBrush(
        &D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
            center: D2D_POINT_2F { x: cx, y: icon_cy },
            gradientOriginOffset: D2D_POINT_2F::default(),
            radiusX: width * 0.52,
            radiusY: height * 0.62,
        },
        None,
        &tint_stops,
    )?;
    rt.FillRectangle(&full, &tint_brush);
    if liquid {
        let sheen = vertical(gray_a(1.0, 0.07), gray_a(1.0, 0.0), 0.0, 110.0)?;
        rt.FillRectangle(&rect_f(0.0, 0.0, width, 110.0), &sheen);
    }

    // 3) Glass icon well with a rim lit from above
    let well = rect_f(cx - WELL * 0.5, well_y, WELL, WELL);
    let rounded = |rect: D2D_RECT_F, radius: f32| D2D1_ROUNDED_RECT {
        rect,
        radiusX: radius,
        radiusY: radius,
    };
    let (fill_a, rim_a) = if liquid { (0.13, 0.40) } else { (0.065, 0.26) };
    let well_fill = vertical(
        gray_a(1.0, fill_a),
        gray_a(1.0, fill_a * 0.55),
        well.top,
        well.bottom,
    )?;
    let well_rim = vertical(
        gray_a(1.0, rim_a),
        gray_a(1.0, rim_a * 0.28),
        well.top,
        well.bottom,
    )?;
    rt.FillRoundedRectangle(&rounded(well, 27.0), &well_fill);
    rt.DrawRoundedRectangle(
        &rounded(
            rect_f(well.left + 0.5, well.top + 0.5, WELL - 1.0, WELL - 1.0),
            26.5,
        ),
        &well_rim,
        1.0,
        None,
    );

    // 4) App icon
    if let Some(icon) = card.icon {
        draw_fallback_icon(rt, icon, rect_f(cx - 30.0, icon_cy - 30.0, 60.0, 60.0))?;
    }

    // 5) Minimized badge on the well's corner
    if card.is_iconic {
        let (bx, by) = (well.right - 7.0, well.bottom - 7.0);
        let badge = D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: bx, y: by },
            radiusX: 14.0,
            radiusY: 14.0,
        };
        let badge_fill = if liquid {
            rgb(0.170, 0.196, 0.262)
        } else {
            rgb(0.125, 0.130, 0.148)
        };
        rt.FillEllipse(&badge, &solid(badge_fill)?);
        rt.DrawEllipse(&badge, &solid(gray_a(1.0, 0.20))?, 1.0, None);
        rt.FillRoundedRectangle(
            &rounded(rect_f(bx - 5.5, by + 2.0, 11.0, 2.0), 1.0),
            &solid(rgb(0.90, 0.92, 0.95))?,
        );
    }

    // 6) App name over the window title
    let (primary, secondary) = fallback_labels(card.app_name, card.subtitle);
    let (ink, muted) = if liquid {
        (rgb(1.0, 1.0, 1.0), rgb(0.74, 0.79, 0.87))
    } else {
        (rgb(0.96, 0.97, 0.985), rgb(0.60, 0.62, 0.68))
    };
    for (text, fmt, y, h, color) in [
        (primary, fmt_app, 222.0, 36.0, ink),
        (secondary, fmt_sub, 259.0, 22.0, muted),
    ] {
        let wide: Vec<u16> = text.encode_utf16().collect();
        rt.DrawText(
            &wide,
            fmt,
            &rect_f(56.0, y, width - 112.0, h),
            &solid(color)?,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }
    Ok(())
}

/// Primary and secondary text of a fallback card. The badge alone says that it is minimized.
fn fallback_labels<'a>(app_name: &'a str, subtitle: &'a str) -> (&'a str, &'a str) {
    match (app_name.is_empty(), subtitle.is_empty()) {
        (true, true) => ("Window", ""),
        (true, false) => (subtitle, ""),
        (false, _) if subtitle.eq_ignore_ascii_case(app_name) => (app_name, ""),
        (false, _) => (app_name, subtitle),
    }
}

unsafe fn draw_fallback_icon(
    rt: &ID2D1RenderTarget,
    icon: &RawIcon,
    dest: D2D_RECT_F,
) -> Result<()> {
    if icon.width == 0
        || icon.height == 0
        || icon.bgra.len() != (icon.width as usize) * (icon.height as usize) * 4
    {
        return Ok(());
    }
    let bmp = rt.CreateBitmap(
        D2D_SIZE_U {
            width: icon.width,
            height: icon.height,
        },
        Some(icon.bgra.as_ptr() as *const _),
        icon.width * 4,
        &D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        },
    )?;
    if let Ok(dc) = rt.cast::<ID2D1DeviceContext>() {
        dc.DrawBitmap(
            &bmp,
            Some(&dest),
            1.0,
            D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
            None,
            None,
        );
    } else {
        rt.DrawBitmap(
            &bmp,
            Some(&dest),
            1.0,
            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
            None,
        );
    }
    Ok(())
}

/// Renders fallback cards on the GPU at the size the focused card has on screen, so their text
/// stays sharp and opening the switcher does no per-pixel CPU work.
struct FallbackPainter {
    device: ID3D11Device,
    dc: ID2D1DeviceContext,
    fmt_app: IDWriteTextFormat,
    fmt_sub: IDWriteTextFormat,
    scale: f32,
}

impl FallbackPainter {
    /// `card_h_px` is the on-screen height of the focused card in physical pixels.
    unsafe fn new(gfx: &GfxContext, card_h_px: f32) -> Result<Self> {
        let (fmt_app, fmt_sub) = create_fallback_text_formats(&gfx.dwrite)?;
        let dc = gfx
            .d2d_device
            .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
        dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        Ok(Self {
            device: gfx.d3d_device.clone(),
            dc,
            fmt_app,
            fmt_sub,
            scale: (card_h_px / FALLBACK_CARD_H as f32).clamp(1.0, 2.0),
        })
    }

    unsafe fn paint(
        &self,
        card: &FallbackCard<'_>,
        aspect: f32,
    ) -> Result<ID3D11ShaderResourceView> {
        let height = (FALLBACK_CARD_H as f32 * self.scale).round();
        let width = (height * aspect).round();
        let (texture, _) = create_render_texture(&self.device, width as u32, height as u32)?;
        let dpi = 96.0 * height / FALLBACK_CARD_H as f32;
        let target = bitmap_from_texture(
            &self.dc,
            &texture,
            D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            dpi,
        )?;
        self.dc.SetTarget(&target);
        self.dc.SetDpi(dpi, dpi);
        self.dc.BeginDraw();
        let drawn = draw_fallback_card(
            &self.dc,
            &self.fmt_app,
            &self.fmt_sub,
            card,
            width * 96.0 / dpi,
        );
        let ended = self.dc.EndDraw(None, None);
        self.dc.SetTarget(None);
        drawn.and(ended)?;

        let mut srv = None;
        self.device
            .CreateShaderResourceView(&texture, None, Some(&mut srv))?;
        srv.ok_or_else(|| E_FAIL.into())
    }
}

/// Bakes a crisp 640×400 fallback card in premultiplied BGRA (`alpha == 255`) for the given theme.
#[cfg(test)]
pub fn bake_fallback_card_bgra_themed(
    app_name: &str,
    subtitle: &str,
    icon: Option<&RawIcon>,
    is_iconic: bool,
    is_liquid_glass: bool,
) -> Option<(u32, u32, Vec<u8>)> {
    use windows::Win32::Graphics::Direct2D::{
        D2D1CreateFactory, ID2D1Factory1, D2D1_FACTORY_TYPE_SINGLE_THREADED,
        D2D1_RENDER_TARGET_PROPERTIES,
    };
    use windows::Win32::Graphics::DirectWrite::{DWriteCreateFactory, DWRITE_FACTORY_TYPE_SHARED};
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
        WICBitmapCacheOnLoad,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
    };
    let (w, h) = (FALLBACK_CARD_W, FALLBACK_CARD_H);
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let d2d_factory: ID2D1Factory1 =
            D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
        let (fmt_app, fmt_sub) = create_fallback_text_formats(&dwrite).ok()?;
        let bitmap = wic
            .CreateBitmap(w, h, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)
            .ok()?;
        let rt = d2d_factory
            .CreateWicBitmapRenderTarget(
                &bitmap,
                &D2D1_RENDER_TARGET_PROPERTIES {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    ..Default::default()
                },
            )
            .ok()?;
        let card = FallbackCard {
            app_name,
            subtitle,
            icon,
            is_iconic,
            is_liquid_glass,
        };
        rt.BeginDraw();
        let drawn = draw_fallback_card(&rt, &fmt_app, &fmt_sub, &card, w as f32);
        let ended = rt.EndDraw(None, None);
        drawn.and(ended).ok()?;
        let mut out = vec![0u8; (w as usize) * (h as usize) * 4];
        bitmap.CopyPixels(std::ptr::null(), w * 4, &mut out).ok()?;
        Some((w, h, out))
    }
}

/// Bakes a crisp 640×400 smoked-obsidian fallback card in premultiplied BGRA (`alpha == 255`).
#[cfg(test)]
pub fn bake_fallback_card_bgra(
    app_name: &str,
    subtitle: &str,
    icon: Option<&RawIcon>,
    is_iconic: bool,
) -> Option<(u32, u32, Vec<u8>)> {
    bake_fallback_card_bgra_themed(app_name, subtitle, icon, is_iconic, false)
}
fn downscale_bgra_crop(
    src: &[u8],
    src_pitch: usize,
    crop_x: u32,
    crop_y: u32,
    crop_w: u32,
    crop_h: u32,
) -> Option<(u32, u32, Vec<u8>)> {
    if crop_w < 8 || crop_h < 8 {
        return None;
    }
    let scale = (MAX_CAPTURE_W as f32 / crop_w as f32)
        .min(MAX_CAPTURE_H as f32 / crop_h as f32)
        .min(1.0);
    let dst_w = ((crop_w as f32 * scale).round() as u32).max(2);
    let dst_h = ((crop_h as f32 * scale).round() as u32).max(2);

    let mut out = vec![0u8; (dst_w as usize) * (dst_h as usize) * 4];
    let mut non_black = 0usize;

    for dy in 0..dst_h {
        let sy = crop_y + ((dy as f32 + 0.5) * crop_h as f32 / dst_h as f32).floor() as u32;
        let sy = sy.min(crop_y + crop_h - 1) as usize;
        let row = &src[sy * src_pitch..];
        for dx in 0..dst_w {
            let sx = crop_x + ((dx as f32 + 0.5) * crop_w as f32 / dst_w as f32).floor() as u32;
            let sx = sx.min(crop_x + crop_w - 1) as usize;
            let si = sx * 4;
            let di = ((dy * dst_w + dx) as usize) * 4;
            let b = row[si];
            let g = row[si + 1];
            let r = row[si + 2];
            if b > 4 || g > 4 || r > 4 {
                non_black += 1;
            }
            out[di] = b;
            out[di + 1] = g;
            out[di + 2] = r;
            out[di + 3] = 255;
        }
    }

    if non_black == 0 {
        None
    } else {
        Some((dst_w, dst_h, out))
    }
}

struct RoInitGuard {
    should_uninit: bool,
}

impl RoInitGuard {
    unsafe fn new() -> Self {
        let should_uninit = RoInitialize(RO_INIT_MULTITHREADED).is_ok();
        Self { should_uninit }
    }
}

impl Drop for RoInitGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe { RoUninitialize() };
        }
    }
}

struct WgcCaptureGuard {
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    token: Option<windows::Foundation::EventRegistrationToken>,
}

impl Drop for WgcCaptureGuard {
    fn drop(&mut self) {
        if let Some(tok) = self.token.take() {
            let _ = self.pool.RemoveFrameArrived(tok);
        }
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

/// Returns `true` for Chromium / Electron top-level window classes (`Chrome_WidgetWin_*`)
/// whose DirectComposition swapchains can wedge when probed with `PrintWindow(PW_RENDERFULLCONTENT)`.
pub fn is_chromium_window_class(class_name: &str) -> bool {
    class_name
        .trim()
        .to_ascii_lowercase()
        .starts_with("chrome_widgetwin_")
}

/// Returns `true` when the interior client region of a captured BGRA bitmap looks complete
/// (neither blank/black nor a uniform chrome-only fill such as GPU/DComp windows under PrintWindow).
pub fn print_window_interior_is_valid(w: u32, h: u32, bgra: &[u8]) -> bool {
    if w == 0 || h == 0 || bgra.len() != (w as usize) * (h as usize) * 4 {
        return false;
    }
    let (x0, x1, y0, y1) = if h > 96 && w > 48 {
        (12, w - 12, 40, h - 12)
    } else {
        (0, w, 0, h)
    };
    let ref_idx = ((y0 as usize) * (w as usize) + (x0 as usize)) * 4;
    let ref_b = bgra[ref_idx] as i16;
    let ref_g = bgra[ref_idx + 1] as i16;
    let ref_r = bgra[ref_idx + 2] as i16;

    let mut total = 0usize;
    let mut non_black = 0usize;
    let mut matching_ref = 0usize;
    for y in y0..y1 {
        let row_base = (y as usize) * (w as usize) * 4;
        for x in x0..x1 {
            let i = row_base + (x as usize) * 4;
            let b = bgra[i];
            let g = bgra[i + 1];
            let r = bgra[i + 2];
            total += 1;
            if b > 4 || g > 4 || r > 4 {
                non_black += 1;
            }
            if (b as i16 - ref_b).abs() <= 2
                && (g as i16 - ref_g).abs() <= 2
                && (r as i16 - ref_r).abs() <= 2
            {
                matching_ref += 1;
            }
        }
    }

    if total == 0 {
        return false;
    }
    let uniform_interior = matching_ref * 1000 > total * 997;
    let blank_interior = non_black * 200 < total;
    !uniform_interior && !blank_interior
}

fn capture_window_wgc(
    hwnd: HWND,
    win_rect: RECT,
    ext_rect: Option<RECT>,
    cancel: &AtomicBool,
) -> Option<(u32, u32, Vec<u8>)> {
    if cancel.load(Ordering::Acquire) {
        return None;
    }
    unsafe {
        let _ro_guard = RoInitGuard::new();
        if !GraphicsCaptureSession::IsSupported().unwrap_or(false) {
            return None;
        }
        let interop: IGraphicsCaptureItemInterop =
            windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>().ok()?;
        let item: GraphicsCaptureItem = interop.CreateForWindow(hwnd).ok()?;
        let item_size = item.Size().ok()?;
        if item_size.Width <= 8 || item_size.Height <= 8 {
            return None;
        }

        if cancel.load(Ordering::Acquire) {
            return None;
        }
        let mut d3d_dev = None;
        let mut d3d_ctx = None;
        let levels = [D3D_FEATURE_LEVEL_11_0];
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut d3d_dev),
            None,
            Some(&mut d3d_ctx),
        )
        .ok()?;
        let d3d_dev = d3d_dev?;
        let d3d_ctx = d3d_ctx?;
        let dxgi_dev: IDXGIDevice = d3d_dev.cast().ok()?;
        let inspectable = CreateDirect3D11DeviceFromDXGIDevice(&dxgi_dev).ok()?;
        let winrt_dev: IDirect3DDevice = inspectable.cast().ok()?;

        if cancel.load(Ordering::Acquire) {
            return None;
        }
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &winrt_dev,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            1,
            item_size,
        )
        .ok()?;
        let session = match pool.CreateCaptureSession(&item) {
            Ok(s) => s,
            Err(_) => {
                let _ = pool.Close();
                return None;
            }
        };
        let mut wgc_guard = WgcCaptureGuard {
            pool,
            session,
            token: None,
        };
        let _ = wgc_guard.session.SetIsBorderRequired(false);
        let _ = wgc_guard.session.SetIsCursorCaptureEnabled(false);

        let (tx, rx) = mpsc::sync_channel::<()>(1);
        let token = wgc_guard
            .pool
            .FrameArrived(&TypedEventHandler::new(
                move |_sender: &Option<Direct3D11CaptureFramePool>, _| {
                    let _ = tx.try_send(());
                    Ok(())
                },
            ))
            .ok()?;
        wgc_guard.token = Some(token);

        if cancel.load(Ordering::Acquire) || wgc_guard.session.StartCapture().is_err() {
            return None;
        }

        let deadline = Instant::now() + Duration::from_millis(160);
        let mut got_frame = false;
        while Instant::now() < deadline {
            if cancel.load(Ordering::Acquire) {
                return None;
            }
            let rem = deadline.saturating_duration_since(Instant::now());
            match rx.recv_timeout(rem.min(Duration::from_millis(10))) {
                Ok(()) => {
                    got_frame = true;
                    break;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        if !got_frame || cancel.load(Ordering::Acquire) {
            return None;
        }

        let frame = wgc_guard.pool.TryGetNextFrame().ok()?;
        let content_size = frame.ContentSize().ok()?;
        let surface = frame.Surface().ok()?;
        let access: IDirect3DDxgiInterfaceAccess = surface.cast().ok()?;
        let src_tex: ID3D11Texture2D = access.GetInterface().ok()?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        src_tex.GetDesc(&mut desc);
        let eff_w = desc.Width.min(content_size.Width.max(1) as u32);
        let eff_h = desc.Height.min(content_size.Height.max(1) as u32);
        if eff_w <= 8 || eff_h <= 8 {
            return None;
        }

        let staging_desc = D3D11_TEXTURE2D_DESC {
            Width: desc.Width,
            Height: desc.Height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let mut staging = None;
        d3d_dev
            .CreateTexture2D(&staging_desc, None, Some(&mut staging))
            .ok()?;
        let staging = staging?;
        d3d_ctx.CopyResource(&staging, &src_tex);

        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        d3d_ctx
            .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
            .ok()?;
        let pitch = mapped.RowPitch as usize;
        let slice = std::slice::from_raw_parts(
            mapped.pData as *const u8,
            pitch * desc.Height as usize,
        );

        // Crop invisible DWM shadow borders if WGC captured full GetWindowRect
        let (cx, cy, cw, ch) = if let Some(ext) = ext_rect {
            let win_w = (win_rect.right - win_rect.left).max(1) as u32;
            let win_h = (win_rect.bottom - win_rect.top).max(1) as u32;
            if (eff_w as i32 - win_w as i32).abs() <= 4
                && (eff_h as i32 - win_h as i32).abs() <= 4
            {
                let x0 = (ext.left - win_rect.left).max(0) as u32;
                let y0 = (ext.top - win_rect.top).max(0) as u32;
                let ew = (ext.right - ext.left).max(1) as u32;
                let eh = (ext.bottom - ext.top).max(1) as u32;
                let clamped_x = x0.min(eff_w - 1);
                let clamped_y = y0.min(eff_h - 1);
                (
                    clamped_x,
                    clamped_y,
                    ew.min(eff_w - clamped_x),
                    eh.min(eff_h - clamped_y),
                )
            } else {
                (0, 0, eff_w, eff_h)
            }
        } else {
            (0, 0, eff_w, eff_h)
        };

        let out = downscale_bgra_crop(slice, pitch, cx, cy, cw, ch);
        d3d_ctx.Unmap(&staging, 0);
        drop(frame);
        out
    }
}

pub fn capture_window_bgra(hwnd_raw: isize, cancel: &AtomicBool) -> Option<(u32, u32, Vec<u8>)> {
    if cancel.load(Ordering::Acquire) {
        return None;
    }
    let hwnd = HWND(hwnd_raw as *mut _);
    if hwnd.0.is_null() {
        return None;
    }
    unsafe {
        if !IsWindow(hwnd).as_bool() || IsIconic(hwnd).as_bool() || IsHungAppWindow(hwnd).as_bool()
        {
            return None;
        }
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect).is_err() {
            return None;
        }
        let src_w = rect.right - rect.left;
        let src_h = rect.bottom - rect.top;
        if src_w <= 8 || src_h <= 8 {
            return None;
        }

        let mut ext_rect = RECT::default();
        let has_ext = DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut ext_rect as *mut RECT as *mut _,
            std::mem::size_of::<RECT>() as u32,
        )
        .is_ok()
            && (ext_rect.right - ext_rect.left) > 8
            && (ext_rect.bottom - ext_rect.top) > 8;

        let (crop_x, crop_y, crop_w, crop_h) = if has_ext {
            let cx = (ext_rect.left - rect.left).clamp(0, src_w - 1);
            let cy = (ext_rect.top - rect.top).clamp(0, src_h - 1);
            let cw = (ext_rect.right - ext_rect.left).clamp(1, src_w - cx);
            let ch = (ext_rect.bottom - ext_rect.top).clamp(1, src_h - cy);
            (cx, cy, cw, ch)
        } else {
            (0, 0, src_w, src_h)
        };

        let mut pw_fallback: Option<(u32, u32, Vec<u8>)> = None;
        let mut pw_looks_complete = false;

        // Avoid PrintWindow(PW_RENDERFULLCONTENT) on Chromium/Electron top-level windows:
        // on Windows 11 it can wedge background DComp swapchains into a black screen until restart.
        let skip_print_window = is_chromium_window_class(&window_class_name(hwnd));
        let screen_dc = if skip_print_window {
            Default::default()
        } else {
            GetDC(None)
        };
        if !screen_dc.0.is_null() {
            let src_dc = CreateCompatibleDC(screen_dc);
            let src_bmp = if !src_dc.0.is_null() {
                CreateCompatibleBitmap(screen_dc, src_w, src_h)
            } else {
                Default::default()
            };
            if !src_dc.0.is_null() && !src_bmp.0.is_null() {
                let old_src = SelectObject(src_dc, src_bmp);
                if !old_src.0.is_null() {
                    if PrintWindow(hwnd, src_dc, PW_RENDERFULLCONTENT).as_bool() {
                        let scale = (MAX_CAPTURE_W as f32 / crop_w as f32)
                            .min(MAX_CAPTURE_H as f32 / crop_h as f32)
                            .min(1.0);
                        let dst_w = ((crop_w as f32 * scale).round() as i32).max(2);
                        let dst_h = ((crop_h as f32 * scale).round() as i32).max(2);

                        let dst_dc = CreateCompatibleDC(screen_dc);
                        if !dst_dc.0.is_null() {
                            let bmi = BITMAPINFO {
                                bmiHeader: BITMAPINFOHEADER {
                                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                                    biWidth: dst_w,
                                    biHeight: -dst_h,
                                    biPlanes: 1,
                                    biBitCount: 32,
                                    biCompression: BI_RGB.0,
                                    ..Default::default()
                                },
                                ..Default::default()
                            };
                            let mut bits_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
                            if let Ok(dib_bmp) = CreateDIBSection(
                                dst_dc,
                                &bmi,
                                DIB_RGB_COLORS,
                                &mut bits_ptr,
                                None,
                                0,
                            ) {
                                let old_dst = SelectObject(dst_dc, dib_bmp);
                                if !old_dst.0.is_null() {
                                    let _ = SetStretchBltMode(dst_dc, HALFTONE);
                                    let _ = SetBrushOrgEx(dst_dc, 0, 0, None);
                                    let stretched = StretchBlt(
                                        dst_dc, 0, 0, dst_w, dst_h, src_dc, crop_x, crop_y,
                                        crop_w, crop_h, SRCCOPY,
                                    )
                                    .as_bool();
                                    let _ = GdiFlush();

                                    if stretched && !bits_ptr.is_null() {
                                        let total_px = (dst_w as usize) * (dst_h as usize);
                                        let raw = std::slice::from_raw_parts_mut(
                                            bits_ptr as *mut u8,
                                            total_px * 4,
                                        );
                                        let mut has_non_black = false;
                                        for px in raw.as_chunks_mut::<4>().0 {
                                            if px[0] > 4 || px[1] > 4 || px[2] > 4 {
                                                has_non_black = true;
                                            }
                                            px[3] = 255;
                                        }
                                        if has_non_black {
                                            pw_looks_complete = print_window_interior_is_valid(
                                                dst_w as u32,
                                                dst_h as u32,
                                                raw,
                                            );
                                            pw_fallback =
                                                Some((dst_w as u32, dst_h as u32, raw.to_vec()));
                                        }
                                    }
                                    SelectObject(dst_dc, old_dst);
                                }
                                let _ = DeleteObject(dib_bmp);
                            }
                            let _ = DeleteDC(dst_dc);
                        }
                    }
                    SelectObject(src_dc, old_src);
                }
            }
            if !src_bmp.0.is_null() {
                let _ = DeleteObject(src_bmp);
            }
            if !src_dc.0.is_null() {
                let _ = DeleteDC(src_dc);
            }
            let _ = ReleaseDC(None, screen_dc);
        }

        if pw_looks_complete {
            return pw_fallback;
        }
        if cancel.load(Ordering::Acquire) {
            return None;
        }

        // Fall back to fast single-frame WGC for DComp / Electron / WebView2 / WindowsTerminal
        capture_window_wgc(hwnd, rect, has_ext.then_some(ext_rect), cancel).or(pw_fallback)
    }
}

// ============================================================================
// Kept Screenshots for Minimized Windows
// ============================================================================

/// Last screenshot of a window as a small in-memory JPEG.
#[derive(Clone)]
pub struct AltTabThumb {
    hwnd_raw: isize,
    /// Windows reuses handles, so the owning process has to match as well.
    pid: u32,
    size: (u32, u32),
    jpeg: Arc<[u8]>,
}

impl AltTabThumb {
    pub fn size(&self) -> (u32, u32) {
        self.size
    }
}

/// Last screenshots of recently shown windows, because Windows stops drawing minimized ones.
/// Holds only JPEG bytes in RAM: nothing touches the disk or the GPU.
#[derive(Default)]
pub struct AltTabThumbCache {
    /// Least recently used first.
    thumbs: Vec<AltTabThumb>,
}

impl AltTabThumbCache {
    pub fn insert(&mut self, thumb: AltTabThumb) {
        self.thumbs.retain(|t| t.hwnd_raw != thumb.hwnd_raw);
        self.thumbs.push(thumb);
        while self.thumbs.len() > MAX_ALT_TAB_CARDS || self.bytes() > MAX_THUMB_CACHE_BYTES {
            self.thumbs.remove(0);
        }
    }

    /// The kept screenshot of `hwnd`, if it is still the same window and may be shown.
    pub fn get(&mut self, hwnd: HWND) -> Option<AltTabThumb> {
        let hwnd_raw = hwnd.0 as isize;
        self.lookup(hwnd_raw, window_pid(hwnd_raw)?)
            .filter(|t| may_picture(t.hwnd_raw, t.pid))
    }

    /// Checks a result from the capture worker on arrival and keeps its compact copy. Returns the
    /// screenshot if its card may show it. `session` is the generation of the open switcher, or
    /// `None` while it is closed or turned off.
    pub fn admit(
        &mut self,
        mut shot: AltTabCapture,
        session: Option<u64>,
    ) -> Option<AltTabCapture> {
        if session != Some(shot.generation) || !shot.is_current() {
            return None;
        }
        if let Some(thumb) = shot.thumb.take() {
            self.insert(thumb);
        }
        Some(shot)
    }

    fn lookup(&mut self, hwnd_raw: isize, pid: u32) -> Option<AltTabThumb> {
        let at = self
            .thumbs
            .iter()
            .position(|t| t.hwnd_raw == hwnd_raw && t.pid == pid)?;
        self.thumbs[at..].rotate_left(1);
        self.thumbs.last().cloned()
    }

    /// Forgets closed windows, handles that now belong to another process, and windows that have
    /// since asked not to be captured.
    pub fn prune(&mut self) {
        self.thumbs.retain(|t| may_picture(t.hwnd_raw, t.pid));
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.thumbs.len()
    }

    pub fn clear(&mut self) {
        self.thumbs = Vec::new();
    }

    fn bytes(&self) -> usize {
        self.thumbs.iter().map(|t| t.jpeg.len()).sum()
    }
}

/// Owning process of a window, or `None` once the window is gone.
fn window_pid(hwnd_raw: isize) -> Option<u32> {
    let hwnd = HWND(hwnd_raw as *mut _);
    let mut pid = 0;
    unsafe {
        if IsWindow(hwnd).as_bool() {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
    }
    (pid != 0).then_some(pid)
}

/// Result of querying a window's display affinity (`GetWindowDisplayAffinity`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CapturePermission {
    /// Confirmed `WDA_NONE`: the window permits screen capture.
    Allowed,
    /// Confirmed `WDA_MONITOR` or `WDA_EXCLUDEFROMCAPTURE`: opted out of capture.
    Protected,
    /// Query failed (e.g. elevated/UIPI or invalid HWND): treat as not confirmed allowed.
    Unknown,
}

/// Queries whether a window allows screen capture. Query failures return [`CapturePermission::Unknown`]
/// rather than [`CapturePermission::Allowed`], so windows whose protection cannot be verified are
/// never captured, kept, or shown.
fn window_capture_permission(hwnd_raw: isize) -> CapturePermission {
    let mut affinity = WDA_NONE.0;
    match unsafe { GetWindowDisplayAffinity(HWND(hwnd_raw as *mut _), &mut affinity) } {
        Ok(()) if affinity == WDA_NONE.0 => CapturePermission::Allowed,
        Ok(()) => CapturePermission::Protected,
        Err(_) => CapturePermission::Unknown,
    }
}

/// Whether a screenshot of this window may be kept or shown: it still exists, still belongs to
/// the same process, and is confirmed to allow capture (`WDA_NONE`).
fn may_picture(hwnd_raw: isize, pid: u32) -> bool {
    window_pid(hwnd_raw) == Some(pid)
        && window_capture_permission(hwnd_raw) == CapturePermission::Allowed
}

/// Runs `encode` at falling quality until the result fits `MAX_THUMB_BYTES`. Gives up as soon as
/// the worker is cancelled, so closing the switcher waits for one attempt at most.
fn encode_within_limit(
    cancel: &AtomicBool,
    mut encode: impl FnMut(f32) -> Option<Vec<u8>>,
) -> Option<Vec<u8>> {
    for quality in THUMB_QUALITIES {
        if cancel.load(Ordering::Acquire) {
            return None;
        }
        if let Some(jpeg) = encode(quality).filter(|j| j.len() <= MAX_THUMB_BYTES) {
            return Some(jpeg);
        }
    }
    None
}

/// WIC JPEG encoder and decoder. Belongs to the thread that created it.
struct ThumbCodec {
    // Released before `_ro` leaves the COM apartment.
    wic: IWICImagingFactory,
    _ro: RoInitGuard,
}

impl ThumbCodec {
    fn new() -> Option<Self> {
        unsafe {
            let ro = RoInitGuard::new();
            let wic = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            Some(Self { wic, _ro: ro })
        }
    }

    /// Shrinks the part of a screenshot that its card shows to at most 640x400 and encodes it.
    /// `None` once cancelled.
    fn encode_bgra_to_jpeg(
        &self,
        w: u32,
        h: u32,
        bgra: &[u8],
        cancel: &AtomicBool,
    ) -> Option<(u32, u32, Vec<u8>)> {
        if w < 2 || h < 2 || bgra.len() != (w as usize) * (h as usize) * 4 {
            return None;
        }
        if cancel.load(Ordering::Acquire) {
            return None;
        }
        let (full_w, full_h) = (w as f32, h as f32);
        let (crop_w, crop_h) = cover_crop(full_w, full_h, clamp_card_aspect(full_w, full_h));
        let src_w = ((full_w * crop_w).round() as u32).clamp(1, w);
        let src_h = ((full_h * crop_h).round() as u32).clamp(1, h);
        let left = ((w - src_w) / 2) as usize * 4;
        let scale = (MAX_THUMB_W as f32 / src_w as f32)
            .min(MAX_THUMB_H as f32 / src_h as f32)
            .min(1.0);
        let dst_w = ((src_w as f32 * scale).round() as u32).max(1);
        let dst_h = ((src_h as f32 * scale).round() as u32).max(1);

        let small = unsafe {
            let source = self
                .wic
                .CreateBitmapFromMemory(
                    src_w,
                    src_h,
                    &GUID_WICPixelFormat32bppBGR,
                    w * 4,
                    &bgra[left..],
                )
                .ok()?;
            let scaler = self.wic.CreateBitmapScaler().ok()?;
            scaler
                .Initialize(&source, dst_w, dst_h, WICBitmapInterpolationModeFant)
                .ok()?;
            let mut small = vec![0u8; (dst_w as usize) * (dst_h as usize) * 4];
            scaler
                .CopyPixels(std::ptr::null(), dst_w * 4, &mut small)
                .ok()?;
            small
        };
        encode_within_limit(cancel, |quality| {
            unsafe { self.write_jpeg(dst_w, dst_h, &small, quality) }.ok()
        })
        .map(|jpeg| (dst_w, dst_h, jpeg))
    }

    unsafe fn write_jpeg(&self, w: u32, h: u32, bgr32: &[u8], quality: f32) -> Result<Vec<u8>> {
        let source =
            self.wic
                .CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppBGR, w * 4, bgr32)?;
        let stream = CreateStreamOnHGlobal(None, true)?;
        let encoder = self
            .wic
            .CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let (mut frame, mut options) = (None, None);
        encoder.CreateNewFrame(&mut frame, &mut options)?;
        let frame = frame.ok_or(E_FAIL)?;
        if let Some(bag) = &options {
            let mut name: Vec<u16> = "ImageQuality\0".encode_utf16().collect();
            let property = PROPBAG2 {
                pstrName: PWSTR(name.as_mut_ptr()),
                ..Default::default()
            };
            bag.Write(1, &property, &VARIANT::from(quality))?;
        }
        frame.Initialize(options.as_ref())?;
        frame.SetSize(w, h)?;
        let mut format = GUID_WICPixelFormat24bppBGR;
        frame.SetPixelFormat(&mut format)?;
        frame.WriteSource(
            &WICConvertBitmapSource(&format, &source)?,
            std::ptr::null(),
        )?;
        frame.Commit()?;
        encoder.Commit()?;

        let mut len = 0u64;
        stream.Seek(0, STREAM_SEEK_END, Some(&mut len))?;
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let mut jpeg = vec![0u8; len as usize];
        let mut read = 0;
        stream
            .Read(jpeg.as_mut_ptr().cast(), jpeg.len() as u32, Some(&mut read))
            .ok()?;
        if read == 0 || read as usize != jpeg.len() {
            return Err(E_FAIL.into());
        }
        Ok(jpeg)
    }

    /// Decodes to opaque BGRA, ready for `upload_card_bgra`.
    fn decode_jpeg_to_bgra(&self, jpeg: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
        unsafe {
            let stream = self.wic.CreateStream().ok()?;
            stream.InitializeFromMemory(jpeg).ok()?;
            let decoder = self
                .wic
                .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
                .ok()?;
            let frame = decoder.GetFrame(0).ok()?;
            let pixels = WICConvertBitmapSource(&GUID_WICPixelFormat32bppBGRA, &frame).ok()?;
            let (mut w, mut h) = (0, 0);
            pixels.GetSize(&mut w, &mut h).ok()?;
            let mut bgra = vec![0u8; (w as usize) * (h as usize) * 4];
            pixels.CopyPixels(std::ptr::null(), w * 4, &mut bgra).ok()?;
            Some((w, h, bgra))
        }
    }
}

/// Marks a kept screenshot as minimized with the badge that the fallback card uses, so an old
/// picture never passes for a live one. Sits in the bottom right corner.
fn stamp_minimized_badge(w: u32, h: u32, bgra: &mut [u8]) {
    let s = h as f32 / FALLBACK_CARD_H as f32;
    let radius = 14.0 * s;
    let (cx, cy) = (w as f32 - 30.0 * s, h as f32 - 30.0 * s);
    let from = |c: f32| (c - radius - 1.0).max(0.0) as u32;
    let to = |c: f32, max: u32| ((c + radius + 2.0).max(0.0) as u32).min(max);
    for y in from(cy)..to(cy, h) {
        for x in from(cx)..to(cx, w) {
            let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
            let dist = (dx * dx + dy * dy).sqrt();
            // Antialiased coverage of the disc, its rim and the 11 x 2 dash
            let disc = (radius + 0.5 - dist).clamp(0.0, 1.0);
            let rim = (1.0 - (dist - radius + 0.5).abs()).clamp(0.0, 1.0);
            let dash_x = (5.5 * s + 0.5 - dx.abs()).clamp(0.0, 1.0);
            let dash_y = (s + 0.5 - (dy - 3.0 * s).abs()).clamp(0.0, 1.0);
            let i = ((y * w + x) * 4) as usize;
            for (px, (fill, ink)) in bgra[i..i + 3]
                .iter_mut()
                .zip([(38.0, 242.0), (33.0, 235.0), (32.0, 230.0)])
            {
                let mut c = *px as f32;
                c += (fill - c) * disc;
                c += (255.0 - c) * rim * 0.20;
                c += (ink - c) * dash_x * dash_y;
                *px = c.round() as u8;
            }
        }
    }
}

/// One screenshot on its way from the capture worker to the switcher.
pub struct AltTabCapture {
    pub generation: u64,
    pub idx: usize,
    hwnd_raw: isize,
    pid: u32,
    /// Decoded from the cache for a minimized window, not captured just now.
    kept: bool,
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
    /// Compact copy to keep for when the window is minimized. Only live screenshots have one.
    pub thumb: Option<AltTabThumb>,
}

impl AltTabCapture {
    /// A live screenshot of `hwnd` with a compact copy, as the worker would send it.
    #[cfg(test)]
    pub fn live_for_test(generation: u64, hwnd: HWND) -> Self {
        let hwnd_raw = hwnd.0 as isize;
        let pid = window_pid(hwnd_raw).unwrap();
        Self {
            generation,
            idx: 0,
            hwnd_raw,
            pid,
            kept: false,
            width: 1,
            height: 1,
            bgra: vec![255; 4],
            thumb: Some(AltTabThumb {
                hwnd_raw,
                pid,
                size: (1, 1),
                jpeg: vec![0; 10].into(),
            }),
        }
    }

    /// Still true to its window, which may have changed while the worker was busy. A kept picture
    /// is outdated once its window is restored. A live one stays valid if it gets minimized.
    fn is_current(&self) -> bool {
        may_picture(self.hwnd_raw, self.pid)
            && (!self.kept || unsafe { IsIconic(HWND(self.hwnd_raw as *mut _)).as_bool() })
    }
}

/// Body of the capture worker: decodes kept screenshots of minimized windows, then captures the
/// visible ones. Stops when cancelled or once `deliver` returns `false`.
pub fn run_alt_tab_capture(
    generation: u64,
    kept: Vec<(usize, AltTabThumb)>,
    visible: Vec<(usize, isize)>,
    cancel: &AtomicBool,
    mut deliver: impl FnMut(AltTabCapture) -> bool,
) {
    let cancelled = || cancel.load(Ordering::Acquire);
    let codec = ThumbCodec::new();
    for (idx, thumb) in kept {
        if cancelled() {
            return;
        }
        let decoded = codec
            .as_ref()
            .and_then(|c| c.decode_jpeg_to_bgra(&thumb.jpeg));
        let Some((width, height, mut bgra)) = decoded else {
            continue; // The logo card stays.
        };
        if cancelled() {
            return;
        }
        stamp_minimized_badge(width, height, &mut bgra);
        if !deliver(AltTabCapture {
            generation,
            idx,
            hwnd_raw: thumb.hwnd_raw,
            pid: thumb.pid,
            kept: true,
            width,
            height,
            bgra,
            thumb: None,
        }) {
            return;
        }
    }
    for (idx, hwnd_raw) in visible {
        if cancelled() {
            return;
        }
        let Some(pid) = window_pid(hwnd_raw).filter(|&pid| may_picture(hwnd_raw, pid)) else {
            continue;
        };
        let Some((width, height, bgra)) = capture_window_bgra(hwnd_raw, cancel) else {
            continue;
        };
        if cancelled() {
            return;
        }
        // Blank frames, and windows that were closed or minimized meanwhile, are not worth keeping.
        let keep = window_pid(hwnd_raw) == Some(pid)
            && !unsafe { IsIconic(HWND(hwnd_raw as *mut _)).as_bool() }
            && print_window_interior_is_valid(width, height, &bgra);
        let thumb = codec.as_ref().filter(|_| keep).and_then(|codec| {
            let (w, h, jpeg) = codec.encode_bgra_to_jpeg(width, height, &bgra, cancel)?;
            Some(AltTabThumb {
                hwnd_raw,
                pid,
                size: (w, h),
                jpeg: jpeg.into(),
            })
        });
        if cancelled() {
            return;
        }
        if !deliver(AltTabCapture {
            generation,
            idx,
            hwnd_raw,
            pid,
            kept: false,
            width,
            height,
            bgra,
            thumb,
        }) {
            return;
        }
    }
}

unsafe fn upload_immutable_bgra(
    device: &ID3D11Device,
    width: u32,
    height: u32,
    bgra: &[u8],
) -> Result<ID3D11ShaderResourceView> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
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
    device.CreateTexture2D(&desc, Some(&init), Some(&mut tex))?;
    let tex = tex.unwrap();

    let srv_desc = D3D11_SHADER_RESOURCE_VIEW_DESC {
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        ViewDimension: D3D11_SRV_DIMENSION_TEXTURE2D,
        Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
            Texture2D: D3D11_TEX2D_SRV {
                MostDetailedMip: 0,
                MipLevels: 1,
            },
        },
    };
    let mut srv = None;
    device.CreateShaderResourceView(&tex, Some(&srv_desc), Some(&mut srv))?;
    Ok(srv.unwrap())
}

// ============================================================================
// Offscreen 3D Layer & Pipeline Isolation
// ============================================================================

unsafe fn create_render_texture(
    device: &ID3D11Device,
    width: u32,
    height: u32,
) -> Result<(ID3D11Texture2D, ID3D11RenderTargetView)> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE).0 as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let mut texture = None;
    device.CreateTexture2D(&desc, None, Some(&mut texture))?;
    let texture: ID3D11Texture2D = texture.ok_or(E_FAIL)?;
    let mut rtv = None;
    device.CreateRenderTargetView(&texture, None, Some(&mut rtv))?;
    Ok((texture, rtv.ok_or(E_FAIL)?))
}

unsafe fn bitmap_from_texture(
    dc: &ID2D1DeviceContext,
    texture: &ID3D11Texture2D,
    options: windows::Win32::Graphics::Direct2D::D2D1_BITMAP_OPTIONS,
    dpi: f32,
) -> Result<ID2D1Bitmap1> {
    dc.CreateBitmapFromDxgiSurface(
        &texture.cast::<IDXGISurface>()?,
        Some(&D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: dpi,
            dpiY: dpi,
            bitmapOptions: options,
            ..Default::default()
        }),
    )
}

impl SceneTarget {
    unsafe fn new(
        device: &ID3D11Device,
        dc: &ID2D1DeviceContext,
        width: u32,
        height: u32,
    ) -> Result<Self> {
        let (texture, rtv) = create_render_texture(device, width, height)?;
        let bitmap = bitmap_from_texture(dc, &texture, D2D1_BITMAP_OPTIONS_NONE, 96.0)?;
        Ok(Self {
            width,
            height,
            texture,
            rtv,
            bitmap,
        })
    }
}

impl IsolatedPipeline {
    /// `None` when the runtime predates D3D 11.1; the guard then falls back to manual cleanup.
    unsafe fn new(device: &ID3D11Device, ctx: &ID3D11DeviceContext) -> Option<Self> {
        let device1: ID3D11Device1 = device.cast().ok()?;
        let ctx1: ID3D11DeviceContext1 = ctx.cast().ok()?;
        let mut state = None;
        device1
            .CreateDeviceContextState(
                0,
                &[D3D_FEATURE_LEVEL_11_0],
                D3D11_SDK_VERSION,
                &ID3D11Device1::IID,
                None,
                Some(&mut state),
            )
            .ok()?;
        Some(Self {
            ctx1,
            state: state?,
        })
    }
}

impl<'a> PipelineGuard<'a> {
    unsafe fn enter(ctx: &'a ID3D11DeviceContext, pipeline: Option<&'a IsolatedPipeline>) -> Self {
        let saved = pipeline.and_then(|p| {
            let mut previous = None;
            p.ctx1
                .SwapDeviceContextState(&p.state, Some(&mut previous));
            previous.map(|state| (&p.ctx1, state))
        });
        if saved.is_none() {
            // Direct2D may have left stages bound that the 3D pass never sets itself.
            ctx.ClearState();
        }
        Self { ctx, saved }
    }
}

impl Drop for PipelineGuard<'_> {
    fn drop(&mut self) {
        unsafe {
            // Unbinds every stage, which also drops references to card textures and the scene.
            self.ctx.ClearState();
            if let Some((ctx1, previous)) = self.saved.take() {
                ctx1.SwapDeviceContextState(&previous, None);
            }
        }
    }
}

/// Frame bounds without the invisible resize borders, falling back to the raw window rect.
fn visible_window_rect(hwnd: HWND) -> Option<RECT> {
    let mut rect = RECT::default();
    unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut rect as *mut RECT as *mut _,
            std::mem::size_of::<RECT>() as u32,
        )
        .or_else(|_| GetWindowRect(hwnd, &mut rect))
        .ok()?;
    }
    (rect.right - rect.left > 8 && rect.bottom - rect.top > 8).then_some(rect)
}

fn clamp_card_aspect(width: f32, height: f32) -> f32 {
    (width / height.max(1.0)).clamp(MIN_CARD_ASPECT, MAX_CARD_ASPECT)
}

/// Fraction `(w, h)` of a `width x height` screenshot that covers a card without distorting it.
/// The shader crops the sides evenly and the height from the bottom, keeping the title bar.
fn cover_crop(width: f32, height: f32, card_aspect: f32) -> (f32, f32) {
    let aspect = width / height.max(1.0);
    (
        (card_aspect / aspect).min(1.0),
        (aspect / card_aspect).min(1.0),
    )
}

/// Capitalizes executable names such as `chrome` for display.
fn display_app_name(name: &str) -> String {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

// ============================================================================
// AltTab3DView Implementation
// ============================================================================

impl AltTab3DView {
    pub fn new(gfx: &GfxContext, hwnd: HWND, w: u32, h: u32, dpi: f32) -> Result<Self> {
        let surface = CompositionSurface::new(gfx, hwnd, w, h, dpi)?;

        unsafe {
            #[cfg(has_precompiled_alt_tab_3d)]
            let (vs, ps) = {
                let mut vs = None;
                gfx.d3d_device
                    .CreateVertexShader(ALT_TAB_3D_VS_CSO, None, Some(&mut vs))?;
                let mut ps = None;
                gfx.d3d_device
                    .CreatePixelShader(ALT_TAB_3D_PS_CSO, None, Some(&mut ps))?;
                (vs.unwrap(), ps.unwrap())
            };

            #[cfg(not(has_precompiled_alt_tab_3d))]
            let (vs, ps) = {
                let vs_blob = compile_shader(ALT_TAB_3D_HLSL, s!("VSMain"), s!("vs_5_0"))?;
                let ps_blob = compile_shader(ALT_TAB_3D_HLSL, s!("PSMain"), s!("ps_5_0"))?;
                let vs_bytes = std::slice::from_raw_parts(
                    vs_blob.GetBufferPointer() as *const u8,
                    vs_blob.GetBufferSize(),
                );
                let ps_bytes = std::slice::from_raw_parts(
                    ps_blob.GetBufferPointer() as *const u8,
                    ps_blob.GetBufferSize(),
                );

                let mut vs = None;
                gfx.d3d_device
                    .CreateVertexShader(vs_bytes, None, Some(&mut vs))?;
                let mut ps = None;
                gfx.d3d_device
                    .CreatePixelShader(ps_bytes, None, Some(&mut ps))?;
                (vs.unwrap(), ps.unwrap())
            };

            let cbuf_desc = D3D11_BUFFER_DESC {
                ByteWidth: std::mem::size_of::<CardCB>() as u32,
                Usage: D3D11_USAGE_DYNAMIC,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                MiscFlags: 0,
                StructureByteStride: 0,
            };
            let mut cbuf = None;
            gfx.d3d_device
                .CreateBuffer(&cbuf_desc, None, Some(&mut cbuf))?;

            let samp_desc = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                MipLODBias: 0.0,
                MaxAnisotropy: 1,
                ComparisonFunc: D3D11_COMPARISON_NEVER,
                BorderColor: [0.0; 4],
                MinLOD: 0.0,
                MaxLOD: f32::MAX,
            };
            let mut sampler = None;
            gfx.d3d_device
                .CreateSamplerState(&samp_desc, Some(&mut sampler))?;

            // Dual-source: the shader outputs colour and occlusion separately (see `PSOut`)
            let mut blend_desc = D3D11_BLEND_DESC::default();
            blend_desc.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D11_BLEND_ONE,
                DestBlend: D3D11_BLEND_INV_SRC1_COLOR,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE,
                DestBlendAlpha: D3D11_BLEND_INV_SRC1_ALPHA,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            let mut blend_state = None;
            gfx.d3d_device
                .CreateBlendState(&blend_desc, Some(&mut blend_state))?;

            let raster_desc = D3D11_RASTERIZER_DESC {
                FillMode: D3D11_FILL_SOLID,
                CullMode: D3D11_CULL_NONE,
                FrontCounterClockwise: false.into(),
                DepthBias: 0,
                DepthBiasClamp: 0.0,
                SlopeScaledDepthBias: 0.0,
                DepthClipEnable: true.into(),
                ScissorEnable: false.into(),
                MultisampleEnable: false.into(),
                AntialiasedLineEnable: false.into(),
            };
            let mut raster_state = None;
            gfx.d3d_device
                .CreateRasterizerState(&raster_desc, Some(&mut raster_state))?;

            let depth_desc = D3D11_DEPTH_STENCIL_DESC {
                DepthEnable: false.into(),
                StencilEnable: false.into(),
                ..Default::default()
            };
            let mut depth_state = None;
            gfx.d3d_device
                .CreateDepthStencilState(&depth_desc, Some(&mut depth_state))?;

            let fmt_title =
                gfx.create_text_format(15.0, FontWeight::SemiBold, TextAlign::Left, false)?;
            let fmt_app =
                gfx.create_text_format(12.0, FontWeight::Normal, TextAlign::Left, false)?;
            let fmt_counter =
                gfx.create_text_format(12.5, FontWeight::SemiBold, TextAlign::Right, false)?;
            let fmt_counter_total =
                gfx.create_text_format(12.5, FontWeight::Normal, TextAlign::Left, false)?;

            Ok(Self {
                surface,
                vs,
                ps,
                cbuf: cbuf.unwrap(),
                sampler: sampler.unwrap(),
                blend_state: blend_state.unwrap(),
                raster_state: raster_state.unwrap(),
                depth_state: depth_state.unwrap(),
                scroll_spring: scroll_spring(0.0),
                open_fade: fade_spring(0.0),
                selected_idx: 0,
                hovered_idx: None,
                cards: Vec::new(),
                scene: None,
                scene_ready: false,
                presented: false,
                pipeline: IsolatedPipeline::new(&gfx.d3d_device, &gfx.d3d_context),
                fmt_title,
                fmt_app,
                fmt_counter,
                fmt_counter_total,
                animate: true,
                last_theme_liquid: None,
                last_card_scale: 1.0,
                last_tilt_deg: 24.0,
            })
        }
    }

    pub fn open_session(
        &mut self,
        gfx: &GfxContext,
        entries: Vec<AltTabWindowEntry>,
        initial_select: usize,
        is_liquid_glass: bool,
    ) {
        self.release_session();
        self.last_theme_liquid = Some(is_liquid_glass);
        self.animate = client_animations_enabled();

        for entry in entries.into_iter().take(MAX_ALT_TAB_CARDS) {
            let icon_bmp = entry.icon.as_ref().and_then(|ic| {
                gfx.load_bitmap_from_bgra(&self.surface.dc, ic.width, ic.height, &ic.bgra)
                    .ok()
            });
            let app_name = if entry.app_name.is_empty() {
                std::path::Path::new(&entry.exe_path)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
            } else {
                &entry.app_name
            };
            // Known up front so the card keeps its shape when the screenshot arrives
            let size = if entry.is_iconic {
                entry.cached_size.map(|(w, h)| (w as f32, h as f32))
            } else {
                visible_window_rect(entry.hwnd)
                    .map(|r| ((r.right - r.left) as f32, (r.bottom - r.top) as f32))
            };
            let card_aspect = size.map_or(DEFAULT_CARD_ASPECT, |(w, h)| clamp_card_aspect(w, h));

            self.cards.push(CapturedCard {
                hwnd: entry.hwnd,
                app_name: display_app_name(app_name),
                title: entry.title,
                capture: None,
                capture_crop: (1.0, 1.0),
                placeholder: None,
                icon_bmp,
                icon_raw: entry.icon,
                is_iconic: entry.is_iconic,
                card_aspect,
                reveal: fade_spring(0.0),
                hover: fade_spring(0.0),
            });
        }
        self.paint_fallback_cards(gfx, is_liquid_glass);
        if self.cards.is_empty() {
            self.selected_idx = 0;
            self.scroll_spring.snap(0.0);
        } else {
            self.selected_idx = initial_select.min(self.cards.len() - 1);
            self.scroll_spring.snap(self.selected_idx as f32);
        }
        self.hovered_idx = None;
        self.open_fade.snap(0.0);
        self.open_fade.target = 1.0;
    }

    pub fn upload_card_bgra(
        &mut self,
        gfx: &GfxContext,
        idx: usize,
        w: u32,
        h: u32,
        bgra: &[u8],
    ) -> bool {
        let Some(card) = self.cards.get_mut(idx) else {
            return false;
        };
        if w == 0 || h == 0 || bgra.len() != (w as usize) * (h as usize) * 4 {
            return false;
        }
        let Ok(srv) = (unsafe { upload_immutable_bgra(&gfx.d3d_device, w, h, bgra) }) else {
            return false;
        };
        card.capture = Some(srv);
        card.card_aspect = clamp_card_aspect(w as f32, h as f32);
        card.capture_crop = cover_crop(w as f32, h as f32, card.card_aspect);
        card.reveal.target = 1.0;
        true
    }

    /// Drops the live GPU screenshot of any displayed card whose window is no longer confirmed
    /// capture-allowed (`WDA_NONE`) and repaints its fallback card. Returns `true` if any card
    /// changed and needs a redraw.
    pub fn drop_protected_captures(&mut self, gfx: &GfxContext, is_liquid_glass: bool) -> bool {
        let mut invalidated = false;
        for card in &mut self.cards {
            if card.capture.is_some()
                && window_capture_permission(card.hwnd.0 as isize) != CapturePermission::Allowed
            {
                card.capture = None;
                card.placeholder = None;
                card.card_aspect = DEFAULT_CARD_ASPECT;
                card.capture_crop = (1.0, 1.0);
                card.reveal.snap(0.0);
                invalidated = true;
            }
        }
        if invalidated {
            self.paint_fallback_cards(gfx, is_liquid_glass);
        }
        invalidated
    }

    /// Drops the offscreen 3D layer, all captured GPU textures and D2D icon bitmaps immediately
    /// (~0 MB idle RAM). Call before hiding the window: it also blanks the swapchain.
    pub fn release_session(&mut self) {
        self.present_blank();
        self.scene = None;
        self.scene_ready = false;
        self.surface.release_refract_snap();
        self.cards.clear();
        self.cards.shrink_to_fit();
        self.hovered_idx = None;
        self.selected_idx = 0;
    }

    /// Leaves a transparent frame behind, so the next open cannot flash this session's pixels
    /// between ShowWindow and its first render.
    fn present_blank(&mut self) {
        if !self.presented {
            return;
        }
        let dc = &self.surface.dc;
        unsafe {
            dc.BeginDraw();
            dc.Clear(Some(&D2D1_COLOR_F::default()));
            if dc.EndDraw(None, None).is_ok()
                && self.surface.swapchain.Present(0, Default::default()).is_ok()
            {
                self.presented = false;
            }
        }
    }

    pub fn step_selection(&mut self, delta: isize) {
        if !self.cards.is_empty() {
            self.select_index(wrap_index(self.selected_idx, delta, self.cards.len()));
        }
    }

    pub fn select_index(&mut self, idx: usize) {
        if idx < self.cards.len() {
            self.selected_idx = idx;
            if self.animate {
                self.scroll_spring.target = idx as f32;
            } else {
                self.scroll_spring.snap(idx as f32);
            }
        }
    }
    pub fn selected_hwnd(&self) -> Option<HWND> {
        self.cards.get(self.selected_idx).map(|c| c.hwnd)
    }

    pub fn is_empty(&self) -> bool {
        self.cards.is_empty()
    }

    /// Advances every spring. Returns `false` once the switcher is at rest.
    pub fn step_animations(&mut self, dt: f32) -> bool {
        // The opening tick also pays for window setup. That time must not skip the entrance.
        let dt = if self.presented { dt } else { dt.min(FIRST_FRAME_STEP) };
        let mut moving = step_spring(&mut self.scroll_spring, dt);
        moving |= step_spring(&mut self.open_fade, dt);
        for card in &mut self.cards {
            moving |= step_spring(&mut card.hover, dt);
            moving |= step_spring(&mut card.reveal, dt);
            if card.capture.is_some() && card.reveal.is_settled() {
                card.placeholder = None;
            }
        }
        moving
    }

    pub fn handle_mouse_move(&mut self, x: f32, y: f32) -> bool {
        let hit = self.hit_test(x, y);
        if hit == self.hovered_idx {
            return false;
        }
        self.hovered_idx = hit;
        for (idx, card) in self.cards.iter_mut().enumerate() {
            card.hover.target = if hit == Some(idx) { 1.0 } else { 0.0 };
        }
        true
    }

    /// `1` as the switcher opens, `0` once settled. Movement is skipped when Windows animations
    /// are off; the fade stays.
    fn entrance(&self) -> f32 {
        if self.animate {
            (1.0 - self.open_fade.value).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// Current pose of card `idx`, shared by rendering and hit-testing.
    fn card_pose(&self, idx: usize) -> CardPose3D {
        let mut pose = card_coverflow_pose_with_tilt(
            idx as f32 - self.scroll_spring.value,
            self.cards[idx].card_aspect,
            self.last_tilt_deg,
        );
        pose.z += ENTRANCE_DEPTH * self.entrance();
        pose
    }

    fn card_h_world(&self) -> f32 {
        CARD_H_WORLD * self.last_card_scale
    }

    /// Hit-tests 3D cards front-to-back (reverse painter's order). Always misses while no cards
    /// are on screen, so a click then cancels. The keyboard still works: the pill names its target.
    pub fn hit_test(&self, x: f32, y: f32) -> Option<usize> {
        if self.cards.is_empty() || !self.scene_ready {
            return None;
        }
        let dpi = self.surface.dpi_scale.max(0.5);
        let vp_w = self.surface.width as f32 / dpi;
        let vp_h = self.surface.height as f32 / dpi;
        let card_h_world = self.card_h_world();

        let order = painter_order_indices(self.cards.len(), self.scroll_spring.value);
        for &idx in order.iter().rev() {
            let card = &self.cards[idx];
            let pose = self.card_pose(idx);
            if pose.alpha <= 0.01 {
                continue;
            }
            let quad = project_card_quad(
                &pose,
                vp_w,
                vp_h,
                card_h_world * card.card_aspect,
                card_h_world,
            );
            if point_in_quad((x, y), quad) {
                return Some(idx);
            }
        }
        None
    }

    pub fn resize(&mut self, _gfx: &GfxContext, w: u32, h: u32, dpi: f32) -> Result<()> {
        self.surface.resize(w, h, dpi)
    }

    /// Paints every card that has no screenshot yet for the given theme.
    fn paint_fallback_cards(&mut self, gfx: &GfxContext, is_liquid_glass: bool) {
        let vp_h = self.surface.height as f32;
        let focused = project_card_bounds(
            &card_coverflow_pose(0.0, DEFAULT_CARD_ASPECT),
            self.surface.width as f32,
            vp_h,
            self.card_h_world() * DEFAULT_CARD_ASPECT,
            self.card_h_world(),
        );
        let Ok(painter) = (unsafe { FallbackPainter::new(gfx, focused.bottom - focused.top) })
        else {
            return;
        };
        for card in self.cards.iter_mut().filter(|c| c.capture.is_none()) {
            let fallback = FallbackCard {
                app_name: &card.app_name,
                subtitle: &card.title,
                icon: card.icon_raw.as_ref(),
                is_iconic: card.is_iconic,
                is_liquid_glass,
            };
            if let Ok(srv) = unsafe { painter.paint(&fallback, card.card_aspect) } {
                card.placeholder = Some(srv);
            }
        }
    }

    /// Renders one frame in two strictly separate phases: all raw D3D11 work goes to offscreen
    /// textures inside an isolated pipeline state, then a single Direct2D batch composes the
    /// backbuffer. Interleaving the two on the backbuffer corrupted compressed GPU tiles.
    pub fn render(&mut self, gfx: &GfxContext, cfg: &AppConfig) {
        if self.cards.is_empty() {
            return; // A stray render after closing must not undo present_blank.
        }
        let is_liquid = cfg.is_liquid_glass();
        self.last_card_scale = cfg.alt_tab_3d_card_scale.clamp(0.75, 1.25);
        self.last_tilt_deg = cfg.alt_tab_3d_tilt_deg.clamp(0.0, 60.0);
        if self.last_theme_liquid != Some(is_liquid) {
            self.last_theme_liquid = Some(is_liquid);
            self.paint_fallback_cards(gfx, is_liquid);
        }

        let fade = self.open_fade.value.clamp(0.0, 1.0);
        let dpi = self.surface.dpi_scale.max(0.5);
        let vp_w_dip = self.surface.width as f32 / dpi;
        let vp_h_dip = self.surface.height as f32 / dpi;
        let visible = fade > 0.005;
        let pill = self.pill_rect(vp_w_dip, vp_h_dip, dpi);

        let mut drew_cards = false;
        let mut pill_glass = None;
        if visible {
            let has_scene = self.ensure_scene(gfx);
            unsafe {
                let _guard = PipelineGuard::enter(&gfx.d3d_context, self.pipeline.as_ref());
                if let Some(scene) = self.scene.as_ref().filter(|_| has_scene) {
                    drew_cards = self.render_3d_cards(&gfx.d3d_context, scene, cfg, fade, dpi);
                }
                pill_glass = self.surface.prerender_glass(
                    cfg,
                    SurfaceRole::IslandPill,
                    pill,
                    self.pill_layout(pill).radius,
                    fade,
                );
            }
        }

        let dc = &self.surface.dc;
        unsafe {
            dc.BeginDraw();
            dc.Clear(Some(&D2D1_COLOR_F::default()));
            self.draw_scrim(cfg, fade, vp_w_dip, vp_h_dip);
            if let Some(scene) = self.scene.as_ref().filter(|_| drew_cards) {
                // Physical pixels map 1:1, so no filtering is wanted.
                dc.DrawBitmap(
                    &scene.bitmap,
                    Some(&rect_f(0.0, 0.0, vp_w_dip, vp_h_dip)),
                    1.0,
                    D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                    None,
                    None,
                );
            }
            if visible {
                self.draw_info_pill(cfg, fade, pill, pill_glass.as_ref());
            }
            let presented_ok = dc.EndDraw(None, None).is_ok()
                && self.surface.swapchain.Present(1, Default::default()).is_ok();
            if presented_ok {
                let _ = gfx.dcomp_device.Commit();
                self.presented = true;
            }
            self.scene_ready = presented_ok && drew_cards;
        }
    }

    /// Creates the offscreen 3D layer on first use and after a resize.
    fn ensure_scene(&mut self, gfx: &GfxContext) -> bool {
        let (w, h) = (self.surface.width, self.surface.height);
        if !self
            .scene
            .as_ref()
            .is_some_and(|s| s.width == w && s.height == h)
        {
            self.scene = None;
            match unsafe { SceneTarget::new(&gfx.d3d_device, &self.surface.dc, w, h) } {
                Ok(scene) => self.scene = Some(scene),
                Err(err) => eprintln!("[alt-tab] could not create the {w}x{h} 3D layer: {err}"),
            }
        }
        self.scene.is_some()
    }

    /// Theme-aware radial scrim respecting `alt_tab_3d_backdrop_dim`.
    unsafe fn draw_scrim(&self, cfg: &AppConfig, fade: f32, vp_w_dip: f32, vp_h_dip: f32) {
        let dim = cfg.alt_tab_3d_backdrop_dim.clamp(0.0, 0.85);
        if dim <= 0.005 {
            return;
        }
        let color = |r: f32, g: f32, b: f32, a: f32| D2D1_COLOR_F {
            r,
            g,
            b,
            a: a.min(0.88) * fade,
        };
        let (center, outer) = if cfg.is_liquid_glass() {
            (
                color(0.055, 0.068, 0.095, dim * 0.58),
                color(0.024, 0.030, 0.044, dim * 0.88),
            )
        } else {
            (
                color(0.035, 0.038, 0.048, dim * 0.82),
                color(0.018, 0.020, 0.026, dim * 1.12),
            )
        };
        let dc = &self.surface.dc;
        let full = rect_f(0.0, 0.0, vp_w_dip, vp_h_dip);
        let radius = vp_w_dip.max(vp_h_dip) * 0.72;
        let brush = dc
            .CreateGradientStopCollection(
                &gradient(center, outer),
                D2D1_COLOR_SPACE_SRGB,
                D2D1_COLOR_SPACE_SRGB,
                D2D1_BUFFER_PRECISION_8BPC_UNORM,
                D2D1_EXTEND_MODE_CLAMP,
                D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED,
            )
            .and_then(|stops| {
                dc.CreateRadialGradientBrush(
                    &D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                        center: D2D_POINT_2F {
                            x: vp_w_dip * 0.5,
                            y: vp_h_dip * 0.44,
                        },
                        gradientOriginOffset: D2D_POINT_2F::default(),
                        radiusX: radius,
                        radiusY: radius,
                    },
                    None,
                    &stops,
                )
            });
        match brush {
            Ok(brush) => dc.FillRectangle(&full, &brush),
            Err(_) => {
                let mid = |a: f32, b: f32| (a + b) * 0.5;
                self.surface.fill_rounded_rect(
                    full,
                    0.0,
                    (
                        mid(center.r, outer.r),
                        mid(center.g, outer.g),
                        mid(center.b, outer.b),
                        mid(center.a, outer.a),
                    ),
                );
            }
        }
    }

    /// Draws every card into `scene`, floor reflections first. Call inside a [`PipelineGuard`].
    /// Returns `true` when at least one card quad was actually drawn.
    unsafe fn render_3d_cards(
        &self,
        ctx: &ID3D11DeviceContext,
        scene: &SceneTarget,
        cfg: &AppConfig,
        fade: f32,
        dpi: f32,
    ) -> bool {
        let vp = D3D11_VIEWPORT {
            TopLeftX: 0.0,
            TopLeftY: 0.0,
            Width: scene.width as f32,
            Height: scene.height as f32,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        };
        let vp_aspect = vp.Width / vp.Height;
        let cbufs = [Some(self.cbuf.clone())];

        ctx.ClearRenderTargetView(&scene.rtv, &[0.0; 4]);
        ctx.OMSetRenderTargets(Some(&[Some(scene.rtv.clone())]), None);
        ctx.RSSetViewports(Some(&[vp]));
        ctx.RSSetState(&self.raster_state);
        ctx.OMSetBlendState(&self.blend_state, None, 0xFFFF_FFFF);
        ctx.OMSetDepthStencilState(&self.depth_state, 0);
        ctx.IASetInputLayout(None);
        ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        ctx.VSSetShader(&self.vs, None);
        ctx.PSSetShader(&self.ps, None);
        ctx.VSSetConstantBuffers(0, Some(&cbufs));
        ctx.PSSetConstantBuffers(0, Some(&cbufs));
        ctx.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));

        let card_h = self.card_h_world();
        let is_liquid = if cfg.is_liquid_glass() { 1.0 } else { 0.0 };
        let dispersion = cfg.glass_dispersion.clamp(0.0, 1.5);

        let order: Vec<(&CapturedCard, CardPose3D)> =
            painter_order_indices(self.cards.len(), self.scroll_spring.value)
                .into_iter()
                .map(|idx| (&self.cards[idx], self.card_pose(idx)))
                .filter(|(_, pose)| pose.alpha * fade > 0.01)
                .collect();

        let constants = |card: &CapturedCard, pose: &CardPose3D, mode: f32| {
            let hover = card.hover.value.clamp(0.0, 1.0);
            let brightness = pose.brightness + 0.16 * hover * (1.0 - pose.focus);
            let content = card.capture.as_ref().or(card.placeholder.as_ref());
            let placeholder_mix = if card.capture.is_some() && card.placeholder.is_some() {
                (1.0 - card.reveal.value).clamp(0.0, 1.0)
            } else {
                0.0
            };
            CardCB {
                mvp: build_card_mvp(pose, vp_aspect, card_h * card.card_aspect, card_h, 0.0),
                params0: [
                    card.card_aspect,
                    brightness.min(1.0),
                    pose.focus,
                    pose.alpha * fade,
                ],
                params1: [
                    if content.is_some() { 1.0 } else { 0.0 },
                    mode,
                    dpi,
                    CARD_RADIUS,
                ],
                params2: [is_liquid, hover, dispersion, placeholder_mix],
                params3: [SHADOW_MARGIN, card.capture_crop.0, card.capture_crop.1, 0.0],
            }
        };
        let bind = |card: &CapturedCard| {
            let content = card.capture.as_ref().or(card.placeholder.as_ref());
            ctx.PSSetShaderResources(0, Some(&[content.cloned(), card.placeholder.clone()]));
        };

        if cfg.alt_tab_3d_reflections {
            for (card, pose) in &order {
                bind(card);
                let drop = -card_h * pose.scale;
                self.draw_card_quad(
                    ctx,
                    CardCB {
                        mvp: build_card_mvp(
                            pose,
                            vp_aspect,
                            card_h * card.card_aspect,
                            card_h,
                            drop,
                        ),
                        ..constants(card, pose, 1.0)
                    },
                );
            }
        }
        let mut drew_card = false;
        for (card, pose) in &order {
            bind(card);
            let _ = self.draw_card_quad(
                ctx,
                CardCB {
                    mvp: build_card_mvp(
                        pose,
                        vp_aspect,
                        card_h * (card.card_aspect + SHADOW_MARGIN * 2.0),
                        card_h * (1.0 + SHADOW_MARGIN * 2.0),
                        0.0,
                    ),
                    ..constants(card, pose, 2.0)
                },
            );
            drew_card |= self.draw_card_quad(ctx, constants(card, pose, 0.0));
        }
        drew_card
    }

    unsafe fn draw_card_quad(&self, ctx: &ID3D11DeviceContext, cb: CardCB) -> bool {
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        if ctx
            .Map(&self.cbuf, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))
            .is_err()
        {
            return false;
        }
        std::ptr::copy_nonoverlapping(
            &cb as *const CardCB as *const u8,
            mapped.pData as *mut u8,
            std::mem::size_of::<CardCB>(),
        );
        ctx.Unmap(&self.cbuf, 0);
        ctx.Draw(6, 0);
        true
    }

    /// Info pill bounds in DIPs, snapped to physical pixels so its hairlines stay sharp.
    fn pill_rect(&self, vp_w_dip: f32, vp_h_dip: f32, dpi: f32) -> D2D_RECT_F {
        let (x, y, w, h) = compute_info_pill_rect_scaled(vp_w_dip, vp_h_dip, self.last_card_scale);
        let snap = |v: f32| (v * dpi).round() / dpi;
        rect_f(
            snap(x),
            snap(y + ENTRANCE_PILL_DROP * self.entrance()),
            w,
            h,
        )
    }

    fn pill_layout(&self, pill: D2D_RECT_F) -> InfoPillLayout {
        let show_app = self.cards.get(self.selected_idx).is_some_and(|card| {
            !card.title.is_empty()
                && !card.app_name.is_empty()
                && !card.title.eq_ignore_ascii_case(&card.app_name)
        });
        info_pill_layout(pill, self.cards.len(), show_app)
    }

    /// Draws the bottom info pill inside the frame's Direct2D batch.
    fn draw_info_pill(
        &self,
        cfg: &AppConfig,
        fade: f32,
        pill: D2D_RECT_F,
        glass: Option<&GlassComposite>,
    ) {
        let Some(sel) = self.cards.get(self.selected_idx) else {
            return;
        };
        let s = &self.surface;
        let layout = self.pill_layout(pill);
        let tokens = ThemeTokens::from_config(cfg);
        let faded = |c: (f32, f32, f32, f32)| (c.0, c.1, c.2, c.3 * fade);

        if cfg.is_liquid_glass() {
            s.draw_prerendered_glass(
                cfg,
                SurfaceRole::IslandPill,
                pill,
                layout.radius,
                fade,
                fade,
                glass,
            );
        } else {
            draw_obsidian_pill(s, cfg, pill, layout.radius, fade);
        }

        // Icon in a softly lit well
        s.fill_rounded_rect(layout.well, layout.well_radius, (1.0, 1.0, 1.0, 0.07 * fade));
        s.stroke_rounded_rect(
            inset_rect(layout.well, 0.5),
            layout.well_radius - 0.5,
            1.0,
            (1.0, 1.0, 1.0, 0.09 * fade),
        );
        if let Some(bmp) = &sel.icon_bmp {
            s.draw_bitmap(bmp, layout.icon, fade);
        }

        let title = if sel.title.is_empty() {
            &sel.app_name
        } else {
            &sel.title
        };
        s.draw_text_themed(
            cfg,
            title,
            &self.fmt_title,
            layout.title,
            faded(tokens.text_primary),
        );
        if let Some(app) = layout.app {
            s.draw_text(&sel.app_name, &self.fmt_app, app, faded(tokens.text_muted));
        }

        if let Some(CounterLayout { badge, split_x }) = layout.counter {
            let radius = (badge.bottom - badge.top) * 0.5;
            s.fill_rounded_rect(badge, radius, faded(tokens.recessed_well));
            s.stroke_rounded_rect(
                inset_rect(badge, 0.5),
                radius - 0.5,
                1.0,
                faded(tokens.recessed_rim),
            );
            s.draw_text(
                &(self.selected_idx + 1).to_string(),
                &self.fmt_counter,
                D2D_RECT_F {
                    right: split_x,
                    ..badge
                },
                faded(tokens.text_primary),
            );
            s.draw_text(
                &format!("/ {}", self.cards.len()),
                &self.fmt_counter_total,
                D2D_RECT_F {
                    left: split_x + 4.5,
                    ..badge
                },
                faded(tokens.text_muted),
            );
        }
    }
}

fn inset_rect(r: D2D_RECT_F, by: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.left + by,
        top: r.top + by,
        right: r.right - by,
        bottom: r.bottom - by,
    }
}

/// Smoked obsidian glass whose shadow, fill and rim all follow `fade`.
fn draw_obsidian_pill(
    s: &CompositionSurface,
    cfg: &AppConfig,
    rect: D2D_RECT_F,
    radius: f32,
    fade: f32,
) {
    for i in (1..=4).rev() {
        let spread = i as f32 * 2.8;
        let mut shadow = inset_rect(rect, -spread);
        shadow.top += i as f32 * 1.8;
        shadow.bottom += i as f32 * 1.4;
        s.fill_rounded_rect(
            shadow,
            radius + spread,
            (0.0, 0.0, 0.0, 0.021 * (5 - i) as f32 * fade),
        );
    }
    let opacity = (cfg.dock_opacity.clamp(0.42, 0.90) * cfg.glass_tint).clamp(0.42, 0.94);
    s.fill_rounded_rect(rect, radius, (0.055, 0.058, 0.064, opacity * fade));
    s.stroke_rounded_rect(
        inset_rect(rect, 0.5),
        radius - 0.5,
        1.0,
        (1.0, 1.0, 1.0, 0.12 * fade),
    );
    s.stroke_lg_rim(rect, radius, 1.0, 0.5, 0.5 * fade);
}

/// Computes `(x, y, w, h)` in DIPs for the bottom info pill, accounting for `card_scale`
/// (`0.75..=1.25`), preserving Dock clearance on tall screens and staying below the focused 3D
/// card on short / high-DPI viewports.
pub fn compute_info_pill_rect_scaled(
    vp_w_dip: f32,
    vp_h_dip: f32,
    card_scale: f32,
) -> (f32, f32, f32, f32) {
    let pill_w = 440.0_f32.min((vp_w_dip - 32.0).max(240.0));
    let pill_h = if vp_h_dip < 520.0 { 44.0 } else { 56.0 };
    let bottom_margin = if vp_h_dip >= 860.0 {
        96.0
    } else {
        (vp_h_dip * 0.095).clamp(12.0, 96.0)
    };

    let safe_scale = card_scale.clamp(0.75, 1.25);
    let card_h_world = CARD_H_WORLD * safe_scale;
    let focused_pose = card_coverflow_pose(0.0, DEFAULT_CARD_ASPECT);
    let focused_bounds = project_card_bounds(
        &focused_pose,
        vp_w_dip,
        vp_h_dip,
        card_h_world * DEFAULT_CARD_ASPECT,
        card_h_world,
    );
    let min_pill_y = focused_bounds.bottom + 12.0;
    let ideal_pill_y = (vp_h_dip - pill_h - bottom_margin).max(20.0);
    let max_pill_y = (vp_h_dip - pill_h - 8.0).max(20.0);
    let pill_y = ideal_pill_y.max(min_pill_y).min(max_pill_y);
    let pill_x = (vp_w_dip - pill_w) * 0.5;
    (pill_x, pill_y, pill_w, pill_h)
}

/// Computes `(x, y, w, h)` in DIPs for the bottom info pill at default `card_scale = 1.0`.
#[cfg(test)]
pub fn compute_info_pill_rect(vp_w_dip: f32, vp_h_dip: f32) -> (f32, f32, f32, f32) {
    compute_info_pill_rect_scaled(vp_w_dip, vp_h_dip, 1.0)
}

/// Placement of the info pill's contents, in DIPs.
#[derive(Debug, Clone, Copy)]
struct InfoPillLayout {
    radius: f32,
    well: D2D_RECT_F,
    well_radius: f32,
    icon: D2D_RECT_F,
    title: D2D_RECT_F,
    /// `None` when the app name would only repeat the title.
    app: Option<D2D_RECT_F>,
    /// `None` when the title needs the room on narrow screens.
    counter: Option<CounterLayout>,
}

#[derive(Debug, Clone, Copy)]
struct CounterLayout {
    badge: D2D_RECT_F,
    /// Right edge of the current index. Fixed for a session, so digits never shift.
    split_x: f32,
}

fn info_pill_layout(pill: D2D_RECT_F, total: usize, show_app: bool) -> InfoPillLayout {
    const TEXT_GAP: f32 = 12.0;
    const DIGIT_W: f32 = 7.4;
    const BADGE_PAD: f32 = 12.0;
    /// Slash and its surrounding space between the two numbers
    const SEPARATOR_W: f32 = 15.0;
    const MIN_TITLE_W: f32 = 120.0;

    let h = pill.bottom - pill.top;
    let compact = h < 50.0;
    let (radius, inset, badge_h, title_h, app_h) = if compact {
        (16.0, 7.0, 22.0, 18.0, 15.0)
    } else {
        (20.0, 9.0, 26.0, 20.0, 16.0)
    };

    // The well's corner is concentric with the pill's
    let well_sz = h - inset * 2.0;
    let well = rect_f(pill.left + inset, pill.top + inset, well_sz, well_sz);
    let icon_sz = (well_sz * 0.7).round();
    let icon_pad = (well_sz - icon_sz) * 0.5;
    let icon = rect_f(well.left + icon_pad, well.top + icon_pad, icon_sz, icon_sz);

    let digits_w = total.max(1).to_string().len() as f32 * DIGIT_W;
    let badge_w = digits_w * 2.0 + SEPARATOR_W + BADGE_PAD * 2.0;
    let badge_inset = (h - badge_h) * 0.5;
    let badge = rect_f(
        pill.right - badge_inset - badge_w,
        pill.top + badge_inset,
        badge_w,
        badge_h,
    );
    let text_x = well.right + TEXT_GAP;
    let fits = badge.left - TEXT_GAP - text_x >= MIN_TITLE_W;
    let counter = fits.then_some(CounterLayout {
        badge,
        split_x: badge.left + BADGE_PAD + digits_w,
    });
    let text_right = if fits {
        badge.left - TEXT_GAP
    } else {
        pill.right - inset - TEXT_GAP * 0.5
    };
    let text_w = (text_right - text_x).max(0.0);

    let block_h = if show_app { title_h + app_h } else { title_h };
    let text_y = pill.top + (h - block_h) * 0.5;
    InfoPillLayout {
        radius,
        well,
        well_radius: radius - inset,
        icon,
        title: rect_f(text_x, text_y, text_w, title_h),
        app: show_app.then(|| rect_f(text_x, text_y + title_h, text_w, app_h)),
        counter,
    }
}

fn wrap_index(current: usize, delta: isize, len: usize) -> usize {
    if len == 0 {
        return 0;
    }
    let cur = (current % len) as isize;
    ((cur + delta).rem_euclid(len as isize)) as usize
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ThemePreset;
    use crate::gfx::dcomp::wide_null;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::GENERIC_WRITE;
    use windows::Win32::Graphics::Direct2D::D2D1CreateDevice;
    use windows::Win32::Graphics::Direct3D::{
        D3D_DRIVER_TYPE_WARP, D3D_PRIMITIVE_TOPOLOGY, D3D_PRIMITIVE_TOPOLOGY_LINELIST,
        D3D_PRIMITIVE_TOPOLOGY_UNDEFINED,
    };
    use windows::Win32::Graphics::Direct3D11::{
        D3D11_INPUT_ELEMENT_DESC, D3D11_INPUT_PER_VERTEX_DATA,
    };
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R32G32B32A32_FLOAT;
    use windows::Win32::Graphics::Imaging::{
        GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA, WICBitmapEncoderNoCache,
    };
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, SetWindowDisplayAffinity, SetWindowLongPtrW, ShowWindow,
        GWL_STYLE, SW_HIDE, SW_SHOWNOACTIVATE, WDA_EXCLUDEFROMCAPTURE, WS_EX_NOACTIVATE,
        WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_MINIMIZE, WS_POPUP,
    };

    /// Cancel flag of a worker that keeps going.
    static RUNNING: AtomicBool = AtomicBool::new(false);

    #[test]
    fn coverflow_pose_is_symmetric_and_centers_focused_card() {
        let center = card_coverflow_pose(0.0, 1.6);
        assert_eq!(center.x, 0.0);
        assert!((center.y - 0.10).abs() < 1e-5);
        assert_eq!(center.z, 0.0);
        assert_eq!(center.yaw_rad, 0.0);
        assert_eq!(center.scale, 1.0);
        assert_eq!(center.brightness, 1.0);
        assert_eq!(center.focus, 1.0);
        assert_eq!(center.alpha, 1.0);

        let left = card_coverflow_pose(-1.5, 1.6);
        let right = card_coverflow_pose(1.5, 1.6);
        assert!((left.x + right.x).abs() < 1e-5);
        assert!((left.yaw_rad + right.yaw_rad).abs() < 1e-5);
        assert!((left.z - right.z).abs() < 1e-5);
        assert!((left.scale - right.scale).abs() < 1e-5);
        assert!((left.brightness - right.brightness).abs() < 1e-5);
        assert!(right.z > 0.45);
        assert!(right.yaw_rad.abs() <= 24.0_f32.to_radians() + 1e-4);

        let n1 = card_coverflow_pose(1.0, 1.6);
        let n2 = card_coverflow_pose(2.0, 1.6);
        let n3 = card_coverflow_pose(3.0, 1.6);
        assert!((n1.brightness - 0.740).abs() < 2e-3, "{}", n1.brightness);
        assert!((n2.brightness - 0.549).abs() < 2e-3, "{}", n2.brightness);
        assert!((n3.brightness - 0.442).abs() < 2e-3, "{}", n3.brightness);
        assert!((n1.x - 0.88 * 1.6).abs() < 1e-5);
        assert!((n2.x - (0.88 + 0.54) * 1.6).abs() < 1e-5);

        let far = card_coverflow_pose(5.5, 1.6);
        assert_eq!(far.alpha, 0.0);
    }

    #[test]
    fn painter_draw_order_sorts_outer_cards_before_focused_center() {
        let order = painter_order_indices(5, 2.0);
        assert_eq!(order.last().copied(), Some(2));
        // Outer cards (0 and 4, distance 2.0) must come before inner cards (1 and 3, distance 1.0)
        assert!(order[0] == 0 || order[0] == 4);
        assert!(order[1] == 0 || order[1] == 4);
        assert!(order[2] == 1 || order[2] == 3);
        assert!(order[3] == 1 || order[3] == 3);
    }

    #[test]
    fn perspective_projection_maps_center_card_inside_clip_space() {
        let center = card_coverflow_pose(0.0, 1.6);
        let bounds = project_card_bounds(&center, 1920.0, 1080.0, 1.6, 1.0);
        assert!(bounds.left > 0.0 && bounds.left < 960.0);
        assert!(bounds.right > 960.0 && bounds.right < 1920.0);
        assert!(bounds.top > 0.0 && bounds.top < 540.0);
        assert!(bounds.bottom > 540.0 && bounds.bottom < 1080.0);
    }

    #[test]
    fn hlsl_3d_alt_tab_shaders_compile_cleanly_with_d3dcompile() {
        assert_eq!(std::mem::size_of::<CardCB>(), 128);
        assert_eq!(std::mem::size_of::<CardCB>() % 16, 0);
        unsafe {
            let vs = compile_shader(ALT_TAB_3D_HLSL, s!("VSMain"), s!("vs_5_0"))
                .expect("alt_tab_3d VSMain failed to compile");
            let ps = compile_shader(ALT_TAB_3D_HLSL, s!("PSMain"), s!("ps_5_0"))
                .expect("alt_tab_3d PSMain failed to compile");
            assert!(vs.GetBufferSize() > 0);
            assert!(ps.GetBufferSize() > 0);
        }
    }

    #[cfg(has_precompiled_alt_tab_3d)]
    #[test]
    fn precompiled_alt_tab_3d_bytecode_is_non_empty() {
        assert!(!ALT_TAB_3D_VS_CSO.is_empty());
        assert!(!ALT_TAB_3D_PS_CSO.is_empty());
        assert_eq!(&ALT_TAB_3D_VS_CSO[..4], b"DXBC");
        assert_eq!(&ALT_TAB_3D_PS_CSO[..4], b"DXBC");
    }

    #[test]
    fn step_selection_wraps_forward_and_backward() {
        assert_eq!(wrap_index(0, -1, 5), 4);
        assert_eq!(wrap_index(4, 1, 5), 0);
        assert_eq!(wrap_index(2, 2, 5), 4);
        assert_eq!(wrap_index(1, -3, 5), 3);
    }

    #[test]
    fn point_in_quad_rejects_tilted_transparent_corner_and_accepts_interior() {
        let side = card_coverflow_pose(1.0, 1.8);
        let quad = project_card_quad(&side, 1920.0, 1080.0, 1.8, 1.0);
        let bounds = project_card_bounds(&side, 1920.0, 1080.0, 1.8, 1.0);
        let center = (
            (quad[0].0 + quad[1].0 + quad[2].0 + quad[3].0) * 0.25,
            (quad[0].1 + quad[1].1 + quad[2].1 + quad[3].1) * 0.25,
        );
        assert!(point_in_quad(center, quad));

        // Top-right corner of the axis-aligned bounding box is outside the perspective-tilted quad
        let aabb_top_right = (bounds.right - 1.0, bounds.top + 1.0);
        assert!(crate::gfx::dcomp::point_in_rect(
            aabb_top_right.0,
            aabb_top_right.1,
            bounds
        ));
        assert!(!point_in_quad(aabb_top_right, quad));
    }

    #[test]
    fn portrait_viewport_scales_camera_so_wide_card_fits_without_clipping() {
        let center = card_coverflow_pose(0.0, 2.0);
        let bounds = project_card_bounds(&center, 1080.0, 1920.0, 2.0, 1.0);
        assert!(bounds.left >= 0.0, "left clipped: {}", bounds.left);
        assert!(bounds.right <= 1080.0, "right clipped: {}", bounds.right);
    }

    #[test]
    fn bake_fallback_card_bgra_produces_valid_premultiplied_buffer() {
        let mut icon_bgra = vec![0u8; 48 * 48 * 4];
        for px in icon_bgra.as_chunks_mut::<4>().0 {
            px[0] = 220;
            px[1] = 140;
            px[2] = 60;
            px[3] = 255;
        }
        let icon = RawIcon {
            width: 48,
            height: 48,
            bgra: icon_bgra,
        };
        let (w, h, bgra) = bake_fallback_card_bgra("Discord", "Direct Messages", Some(&icon), true)
            .expect("bake_fallback_card_bgra should succeed");
        assert_eq!(w, FALLBACK_CARD_W);
        assert_eq!(h, FALLBACK_CARD_H);
        assert_eq!(bgra.len(), (640 * 400 * 4) as usize);

        let mut has_non_zero_rgb = false;
        for px in bgra.as_chunks::<4>().0 {
            assert_eq!(px[3], 255, "every pixel must have alpha == 255");
            if px[0] > 0 || px[1] > 0 || px[2] > 0 {
                has_non_zero_rgb = true;
            }
        }
        assert!(has_non_zero_rgb, "baked card should contain crisp non-zero pixels");

        let (lw, lh, l_bgra) =
            bake_fallback_card_bgra_themed("Discord", "Direct Messages", Some(&icon), true, true)
                .expect("bake_fallback_card_bgra_themed(LiquidGlass) should succeed");
        assert_eq!(lw, FALLBACK_CARD_W);
        assert_eq!(lh, FALLBACK_CARD_H);
        assert_eq!(l_bgra.len(), (640 * 400 * 4) as usize);
        for px in l_bgra.as_chunks::<4>().0 {
            assert_eq!(px[3], 255, "every LiquidGlass pixel must have alpha == 255");
        }
        // Top-left pixel of LiquidGlass crystal-slate card must be visibly lighter/cooler than SmokedObsidian
        let obs_luma = bgra[0] as u32 + bgra[1] as u32 + bgra[2] as u32;
        let liq_luma = l_bgra[0] as u32 + l_bgra[1] as u32 + l_bgra[2] as u32;
        assert!(
            liq_luma > obs_luma,
            "LiquidGlass fallback ({}) should be lighter than SmokedObsidian ({})",
            liq_luma,
            obs_luma
        );
    }

    #[test]
    fn coverflow_pose_with_tilt_supports_flat_glass_and_deep_flip_3d() {
        let flat = card_coverflow_pose_with_tilt(1.0, 1.6, 0.0);
        assert_eq!(flat.yaw_rad, 0.0);
        assert!(flat.x > 1.3 && flat.z > 0.2);

        let deep = card_coverflow_pose_with_tilt(1.5, 1.6, 60.0);
        assert!(deep.yaw_rad.abs() > 44.0_f32.to_radians());
        assert!(deep.yaw_rad.abs() <= 60.0_f32.to_radians() + 1e-4);
        assert!(deep.x < card_coverflow_pose_with_tilt(1.5, 1.6, 0.0).x);
    }

    #[test]
    fn info_pill_clears_scaled_focused_card_at_1080p_and_short_high_dpi_viewport() {
        for (vp_w, vp_h) in [(1920.0_f32, 1080.0_f32), (683.0_f32, 384.0_f32)] {
            let card_scale = 1.25_f32;
            let card_h = CARD_H_WORLD * card_scale;
            let (_px, pill_top, _pw, pill_h) =
                compute_info_pill_rect_scaled(vp_w, vp_h, card_scale);
            let focused_pose = card_coverflow_pose(0.0, DEFAULT_CARD_ASPECT);
            let focused_bounds = project_card_bounds(
                &focused_pose,
                vp_w,
                vp_h,
                card_h * DEFAULT_CARD_ASPECT,
                card_h,
            );
            assert!(
                pill_top > focused_bounds.bottom,
                "at {}x{} (scale {}): pill_top ({}) must be > focused_card_bottom ({})",
                vp_w,
                vp_h,
                card_scale,
                pill_top,
                focused_bounds.bottom
            );
            assert!(
                pill_top + pill_h <= vp_h,
                "at {}x{} (scale {}): pill bottom ({}) must fit inside viewport",
                vp_w,
                vp_h,
                card_scale,
                pill_top + pill_h
            );
        }
    }

    #[test]
    fn print_window_interior_check_rejects_chrome_only_and_accepts_sparse_terminal() {
        let w = 400u32;
        let h = 300u32;

        // 1) Chrome-only GPU capture: bright 40px titlebar + uniform black client interior -> triggers WGC
        let mut chrome_only = vec![0u8; (w * h * 4) as usize];
        for y in 0..36u32 {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                chrome_only[i] = 48;
                chrome_only[i + 1] = 48;
                chrome_only[i + 2] = 52;
                chrome_only[i + 3] = 255;
            }
        }
        for px in chrome_only.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
        assert!(
            !print_window_interior_is_valid(w, h, &chrome_only),
            "chrome-only black interior must trigger WGC fallback"
        );

        // 2) Sparse dark terminal: dark background with ~1.2% crisp text pixels in interior -> valid
        let mut sparse_term = vec![0u8; (w * h * 4) as usize];
        for y in 50..250u32 {
            for x in (20..220u32).step_by(4) {
                if y % 6 == 0 {
                    let i = ((y * w + x) * 4) as usize;
                    sparse_term[i] = 210;
                    sparse_term[i + 1] = 215;
                    sparse_term[i + 2] = 220;
                    sparse_term[i + 3] = 255;
                }
            }
        }
        assert!(
            print_window_interior_is_valid(w, h, &sparse_term),
            "sparse dark terminal with real interior glyphs should be accepted"
        );
    }

    #[test]
    fn info_pill_clears_focused_card_at_1080p_and_short_high_dpi_viewport() {
        for (vp_w, vp_h) in [(1920.0_f32, 1080.0_f32), (683.0_f32, 384.0_f32)] {
            let (_px, pill_top, _pw, pill_h) = compute_info_pill_rect(vp_w, vp_h);
            let focused_pose = card_coverflow_pose(0.0, DEFAULT_CARD_ASPECT);
            let focused_bounds = project_card_bounds(
                &focused_pose,
                vp_w,
                vp_h,
                CARD_H_WORLD * DEFAULT_CARD_ASPECT,
                CARD_H_WORLD,
            );
            assert!(
                pill_top > focused_bounds.bottom,
                "at {}x{}: pill_top ({}) must be > focused_card_bottom ({})",
                vp_w,
                vp_h,
                pill_top,
                focused_bounds.bottom
            );
            assert!(
                pill_top + pill_h <= vp_h,
                "at {}x{}: pill bottom ({}) must fit inside viewport",
                vp_w,
                vp_h,
                pill_top + pill_h
            );
        }
    }

    #[test]
    fn is_chromium_window_class_matches_chromium_and_rejects_native_classes() {
        assert!(is_chromium_window_class("Chrome_WidgetWin_1"));
        assert!(is_chromium_window_class("Chrome_WidgetWin_0"));
        assert!(is_chromium_window_class("chrome_widgetwin_1"));
        assert!(is_chromium_window_class("  Chrome_WidgetWin_2  "));
        assert!(!is_chromium_window_class("Notepad"));
        assert!(!is_chromium_window_class("CabinetWClass"));
        assert!(!is_chromium_window_class("ApplicationFrameWindow"));
        assert!(!is_chromium_window_class(""));
    }

    #[test]
    fn coverflow_pose_recedes_smoothly_without_jumps() {
        let mut prev = card_coverflow_pose(0.0, 1.6);
        for i in 1..=500 {
            let pose = card_coverflow_pose(i as f32 * 0.01, 1.6);
            assert!(pose.brightness < prev.brightness);
            assert!(pose.z >= prev.z && pose.x > prev.x);
            assert!(pose.scale <= prev.scale && pose.focus <= prev.focus);
            assert!(prev.brightness - pose.brightness < 0.01);
            assert!(pose.z - prev.z < 0.02 && pose.x - prev.x < 0.02);
            prev = pose;
        }
        // Only the centered card reads as focused once settled
        assert_eq!(card_coverflow_pose(1.0, 1.6).focus, 0.0);
    }

    #[test]
    fn switcher_springs_are_quick_never_overshoot_and_come_to_rest() {
        // 144Hz, 60Hz, and frames slower than the integrator could take in one step
        for dt in [1.0 / 144.0, 1.0 / 60.0, 1.0 / 30.0, 0.05] {
            for (mut spring, target, budget) in [
                (scroll_spring(0.0), 1.0, 0.45),
                (scroll_spring(15.0), 0.0, 0.60),
                (fade_spring(0.0), 1.0, 0.40),
            ] {
                let start = spring.value;
                spring.target = target;
                let mut elapsed = 0.0;
                while step_spring(&mut spring, dt) {
                    elapsed += dt;
                    let progress = (spring.value - start) / (target - start);
                    assert!((0.0..=1.003).contains(&progress), "dt {dt}: {progress}");
                    assert!(elapsed < budget + dt, "dt {dt}: still moving at {elapsed}s");
                }
                assert_eq!(spring.value, target);
                assert_eq!(spring.velocity, 0.0);
                assert!(!step_spring(&mut spring, dt), "must stay idle at rest");
            }
        }
    }

    #[test]
    fn rapid_tab_spam_keeps_the_wall_moving_forward() {
        let mut spring = scroll_spring(0.0);
        let mut prev = 0.0;
        for frame in 0..60 {
            if frame % 3 == 0 {
                spring.target += 1.0;
            }
            step_spring(&mut spring, 1.0 / 60.0);
            assert!(spring.value > prev && spring.value <= spring.target);
            prev = spring.value;
        }
        // Tabbing every 50ms never leaves the wall more than about two cards behind
        assert!(spring.target - spring.value < 2.2);
    }

    #[test]
    fn screenshots_cover_their_card_without_distortion() {
        assert_eq!(cover_crop(1600.0, 1000.0, 1.6), (1.0, 1.0));
        let (w, h) = cover_crop(3440.0, 1000.0, 2.2);
        assert_eq!(h, 1.0);
        assert!((3440.0 * w / 1000.0 - 2.2).abs() < 1e-3);
        let (w, h) = cover_crop(500.0, 1000.0, 1.15);
        assert_eq!(w, 1.0);
        assert!((500.0 / (1000.0 * h) - 1.15).abs() < 1e-3);
        assert_eq!(clamp_card_aspect(500.0, 1000.0), MIN_CARD_ASPECT);
        assert_eq!(clamp_card_aspect(500.0, 0.0), MAX_CARD_ASPECT);
    }

    #[test]
    fn app_names_are_capitalized_for_display() {
        assert_eq!(display_app_name("chrome"), "Chrome");
        assert_eq!(display_app_name("WindowsTerminal"), "WindowsTerminal");
        assert_eq!(display_app_name(""), "");
    }

    #[test]
    fn info_pill_contents_stay_inside_and_never_overlap() {
        let contains = |outer: D2D_RECT_F, r: D2D_RECT_F| {
            r.left >= outer.left
                && r.right <= outer.right
                && r.top >= outer.top
                && r.bottom <= outer.bottom
        };
        for (vp_w, vp_h) in [
            (1920.0, 1040.0),
            (1366.0, 728.0),
            (683.0, 364.0),
            (400.0, 640.0),
            (240.0, 320.0),
        ] {
            for total in [1usize, 9, 10, MAX_ALT_TAB_CARDS] {
                for show_app in [true, false] {
                    let (x, y, w, h) = compute_info_pill_rect(vp_w, vp_h);
                    let pill = rect_f(x, y, w, h);
                    let l = info_pill_layout(pill, total, show_app);
                    assert!(contains(pill, l.well) && contains(l.well, l.icon));
                    assert!(contains(pill, l.title));
                    assert!(l.title.left > l.well.right);
                    assert!(l.title.right - l.title.left >= 100.0, "{vp_w}x{vp_h}");
                    assert_eq!(l.app.is_some(), show_app);
                    if let Some(app) = l.app {
                        assert!(contains(pill, app) && app.top >= l.title.bottom);
                    }
                    // Text block is optically centered on the icon
                    let text_bottom = l.app.unwrap_or(l.title).bottom;
                    let mid = (l.title.top + text_bottom) * 0.5;
                    assert!((mid - (l.icon.top + l.icon.bottom) * 0.5).abs() < 0.01);
                    if let Some(c) = l.counter {
                        assert!(contains(pill, c.badge) && l.title.right < c.badge.left);
                        assert!(c.split_x > c.badge.left && c.split_x < c.badge.right);
                    }
                }
            }
        }
        // The counter yields to the title only when space is really short
        let counter_at = |w: f32| info_pill_layout(rect_f(0.0, 0.0, w, 56.0), 16, true).counter;
        assert!(counter_at(440.0).is_some());
        assert!(counter_at(240.0).is_none());
    }

    #[test]
    fn info_pill_corner_is_concentric_with_the_icon_well() {
        for h in [44.0, 56.0] {
            let pill = rect_f(0.0, 0.0, 440.0, h);
            let l = info_pill_layout(pill, 7, true);
            assert_eq!(l.radius - l.well_radius, l.well.left - pill.left);
            assert_eq!(l.well.left - pill.left, l.well.top - pill.top);
        }
    }

    /// Software D3D11 device, so pipeline tests run on machines without a GPU.
    fn warp_device() -> (ID3D11Device, ID3D11DeviceContext) {
        let (mut device, mut ctx) = (None, None);
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_WARP,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&[D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut ctx),
            )
            .unwrap();
        }
        (device.unwrap(), ctx.unwrap())
    }

    unsafe fn bound_state(
        ctx: &ID3D11DeviceContext,
    ) -> (Option<ID3D11RenderTargetView>, D3D_PRIMITIVE_TOPOLOGY) {
        let mut rtvs = [None];
        ctx.OMGetRenderTargets(Some(&mut rtvs), None);
        (rtvs[0].take(), ctx.IAGetPrimitiveTopology())
    }

    #[test]
    fn pipeline_guard_isolates_the_3d_pass_and_restores_state_on_early_return() {
        let (device, ctx) = warp_device();
        unsafe {
            let pipeline =
                IsolatedPipeline::new(&device, &ctx).expect("D3D 11.1 context state is available");
            let (_d2d_tex, d2d_rtv) = create_render_texture(&device, 8, 8).unwrap();
            let (_scene_tex, scene_rtv) = create_render_texture(&device, 8, 8).unwrap();
            ctx.OMSetRenderTargets(Some(&[Some(d2d_rtv.clone())]), None);
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_LINELIST);

            let pass = |bail: bool| {
                let _guard = PipelineGuard::enter(&ctx, Some(&pipeline));
                assert!(bound_state(&ctx).0.is_none(), "D2D's target leaked in");
                ctx.OMSetRenderTargets(Some(&[Some(scene_rtv.clone())]), None);
                ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
                if bail {
                    return;
                }
                ctx.ClearRenderTargetView(&scene_rtv, &[0.0; 4]);
            };
            for bail in [true, false, true] {
                pass(bail);
                let (rtv, topology) = bound_state(&ctx);
                assert_eq!(rtv.as_ref(), Some(&d2d_rtv));
                assert_eq!(topology, D3D_PRIMITIVE_TOPOLOGY_LINELIST);
            }
        }
    }

    /// Names of everything still bound that the 3D pass or Direct2D could have set.
    unsafe fn leftover_bindings(ctx: &ID3D11DeviceContext) -> Vec<&'static str> {
        let (rtv, topology) = bound_state(ctx);
        let (mut vs_cb, mut ps_cb, mut samplers, mut srvs) = ([None], [None], [None], [None, None]);
        ctx.VSGetConstantBuffers(0, Some(&mut vs_cb));
        ctx.PSGetConstantBuffers(0, Some(&mut ps_cb));
        ctx.PSGetSamplers(0, Some(&mut samplers));
        ctx.PSGetShaderResources(0, Some(&mut srvs));
        let (mut vs, mut viewports) = (None, 0);
        ctx.VSGetShader(&mut vs, None, None);
        ctx.RSGetViewports(&mut viewports, None);
        [
            ("render target", rtv.is_some()),
            ("topology", topology != D3D_PRIMITIVE_TOPOLOGY_UNDEFINED),
            ("input layout", ctx.IAGetInputLayout().is_ok()),
            ("vertex shader", vs.is_some()),
            ("VS constant buffer", vs_cb[0].is_some()),
            ("PS constant buffer", ps_cb[0].is_some()),
            ("sampler", samplers[0].is_some()),
            ("texture", srvs.iter().any(Option::is_some)),
            ("viewport", viewports > 0),
        ]
        .into_iter()
        .filter_map(|(name, bound)| bound.then_some(name))
        .collect()
    }

    #[test]
    fn pipeline_guard_without_d3d11_1_leaves_nothing_bound() {
        let (device, ctx) = warp_device();
        unsafe {
            let (_tex, rtv) = create_render_texture(&device, 8, 8).unwrap();
            let srv = upload_immutable_bgra(&device, 1, 1, &[255; 4]).unwrap();
            let blob = compile_shader(
                "float4 main(float4 p : POSITION) : SV_Position { return p; }",
                s!("main"),
                s!("vs_5_0"),
            )
            .unwrap();
            let bytes = std::slice::from_raw_parts(
                blob.GetBufferPointer() as *const u8,
                blob.GetBufferSize(),
            );
            let (mut vs, mut layout, mut cbuf, mut sampler) = (None, None, None, None);
            device.CreateVertexShader(bytes, None, Some(&mut vs)).unwrap();
            let element = D3D11_INPUT_ELEMENT_DESC {
                SemanticName: s!("POSITION"),
                Format: DXGI_FORMAT_R32G32B32A32_FLOAT,
                InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
                ..Default::default()
            };
            device
                .CreateInputLayout(&[element], bytes, Some(&mut layout))
                .unwrap();
            let cbuf_desc = D3D11_BUFFER_DESC {
                ByteWidth: 16,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                ..Default::default()
            };
            device
                .CreateBuffer(&cbuf_desc, None, Some(&mut cbuf))
                .unwrap();
            let sampler_desc = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                ComparisonFunc: D3D11_COMPARISON_NEVER,
                ..Default::default()
            };
            device
                .CreateSamplerState(&sampler_desc, Some(&mut sampler))
                .unwrap();

            let bind_everything = || {
                ctx.OMSetRenderTargets(Some(&[Some(rtv.clone())]), None);
                ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
                ctx.IASetInputLayout(layout.as_ref());
                ctx.VSSetShader(vs.as_ref(), None);
                ctx.VSSetConstantBuffers(0, Some(&[cbuf.clone()]));
                ctx.PSSetConstantBuffers(0, Some(&[cbuf.clone()]));
                ctx.PSSetSamplers(0, Some(&[sampler.clone()]));
                ctx.PSSetShaderResources(0, Some(&[Some(srv.clone()), Some(srv.clone())]));
                ctx.RSSetViewports(Some(&[D3D11_VIEWPORT {
                    Width: 8.0,
                    Height: 8.0,
                    MaxDepth: 1.0,
                    ..Default::default()
                }]));
                assert_eq!(leftover_bindings(&ctx).len(), 9, "the check sees every binding");
            };
            bind_everything();
            {
                let _guard = PipelineGuard::enter(&ctx, None);
                assert_eq!(leftover_bindings(&ctx), [""; 0], "leaked into the 3D pass");
                bind_everything();
            }
            assert_eq!(leftover_bindings(&ctx), [""; 0], "leaked into Direct2D");
        }
    }

    #[test]
    fn scene_target_is_a_drawable_premultiplied_layer_at_physical_size() {
        let (device, _ctx) = warp_device();
        unsafe {
            let d2d = D2D1CreateDevice(&device.cast::<IDXGIDevice>().unwrap(), None).unwrap();
            let dc = d2d
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)
                .unwrap();
            let scene = SceneTarget::new(&device, &dc, 321, 123).unwrap();
            let size = scene.bitmap.GetPixelSize();
            assert_eq!((size.width, size.height), (321, 123));
            assert_eq!(scene.bitmap.GetOptions(), D2D1_BITMAP_OPTIONS_NONE);
            assert_eq!(
                scene.bitmap.GetPixelFormat().alphaMode,
                D2D1_ALPHA_MODE_PREMULTIPLIED
            );
            let (mut dpi_x, mut dpi_y) = (0.0, 0.0);
            scene.bitmap.GetDpi(&mut dpi_x, &mut dpi_y);
            assert_eq!((dpi_x, dpi_y), (96.0, 96.0));
        }
    }

    /// Opens a settled session on a hidden window. `None` when the machine cannot host one.
    fn settled_view(
        theme: ThemePreset,
        (w, h): (u32, u32),
        dpi: f32,
        select: usize,
    ) -> Option<(GfxContext, AppConfig, HWND, AltTab3DView)> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let Ok(gfx) = GfxContext::new() else {
            eprintln!("skipped: no Direct3D device available");
            return None;
        };
        let cfg = AppConfig {
            theme,
            glass_live_refraction: false,
            ..AppConfig::default()
        };
        let hwnd = hidden_window();
        let mut view = AltTab3DView::new(&gfx, hwnd, w, h, dpi).unwrap();
        view.open_session(&gfx, fake_entries(), select, cfg.is_liquid_glass());
        upload_fake_captures(&gfx, &mut view);
        while view.step_animations(1.0 / 60.0) {}
        Some((gfx, cfg, hwnd, view))
    }

    #[test]
    fn offscreen_scene_lives_only_as_long_as_the_session() {
        for theme in [ThemePreset::SmokedObsidian, ThemePreset::LiquidGlass] {
            let Some((gfx, cfg, hwnd, mut view)) = settled_view(theme, (640, 400), 1.0, 1) else {
                return;
            };
            assert!(view.scene.is_none(), "created lazily on first render");
            view.render(&gfx, &cfg);
            let scene = view.scene.as_ref().expect("scene exists while open");
            assert_eq!((scene.width, scene.height), (640, 400));

            view.resize(&gfx, 800, 450, 1.0).unwrap();
            view.render(&gfx, &cfg);
            let scene = view.scene.as_ref().unwrap();
            assert_eq!((scene.width, scene.height), (800, 450));

            view.release_session();
            assert!(view.scene.is_none() && view.is_empty());
            // A stray render after closing must not bring the layer back.
            view.render(&gfx, &cfg);
            assert!(view.scene.is_none());
            assert!(!view.step_animations(1.0 / 60.0));
            drop(view);
            unsafe { DestroyWindow(hwnd).unwrap() };
        }
    }

    /// Follows the main loop: open, one tick (step, then render), close, open again.
    #[test]
    fn opening_presents_once_and_never_shows_the_previous_session() {
        for theme in [ThemePreset::SmokedObsidian, ThemePreset::LiquidGlass] {
            let Some((gfx, cfg, hwnd, mut view)) = settled_view(theme, (640, 400), 1.0, 1) else {
                return;
            };
            let liquid = cfg.is_liquid_glass();
            let presents = |view: &AltTab3DView| unsafe {
                view.surface.swapchain.GetLastPresentCount().unwrap()
            };
            // With two flip-model buffers, buffer 1 is the one that was presented last.
            let on_screen_is_blank = |view: &AltTab3DView| {
                let shown: ID3D11Texture2D = unsafe { view.surface.swapchain.GetBuffer(1).unwrap() };
                let (_, _, px) = read_texture(&gfx.d3d_device, &gfx.d3d_context, &shown);
                px.iter().all(|&b| b == 0)
            };

            for session in 0..3 {
                let before = presents(&view);
                view.open_session(&gfx, fake_entries(), 1, liquid);
                assert_eq!(presents(&view), before, "opening draws nothing by itself");
                assert!(session == 0 || on_screen_is_blank(&view), "stale pixels on open");

                // A slow opening tick, as clamped by the main loop
                view.step_animations(0.05);
                let fade = view.open_fade.value;
                assert!(fade > 0.0 && fade < 0.2, "entrance starts from the beginning: {fade}");
                view.render(&gfx, &cfg);
                assert_eq!(presents(&view), before + 1, "one present in the opening tick");
                assert!(!on_screen_is_blank(&view), "and it already shows the switcher");

                view.release_session();
                assert_eq!(presents(&view), before + 2);
                assert!(on_screen_is_blank(&view), "closing leaves a blank frame");
                view.release_session();
                view.render(&gfx, &cfg);
                assert_eq!(presents(&view), before + 2, "stray calls after closing do nothing");
            }
            drop(view);
            unsafe { DestroyWindow(hwnd).unwrap() };
        }
    }

    #[test]
    fn cards_are_only_clickable_while_they_are_on_screen() {
        let (w, h) = (640u32, 400u32);
        let Some((gfx, cfg, hwnd, mut view)) =
            settled_view(ThemePreset::SmokedObsidian, (w, h), 1.0, 1)
        else {
            return;
        };
        let click = (w as f32 * 0.5, h as f32 * 0.45);
        assert_eq!(view.hit_test(click.0, click.1), None, "nothing drawn yet");

        // Early 3 ms opening tick (0.005 < fade <= 0.01): scrim starts, no cards draw yet.
        view.open_fade.snap(0.0081);
        view.render(&gfx, &cfg);
        assert!(!view.scene_ready, "sub-threshold fade draws zero cards");
        assert_eq!(view.hit_test(click.0, click.1), None, "sub-threshold fade is not clickable");

        view.open_fade.snap(1.0);
        view.render(&gfx, &cfg);
        assert_eq!(view.hit_test(click.0, click.1), Some(1));

        // Zero width always fails CreateTexture2D (E_INVALIDARG), including on WARP adapters.
        view.surface.width = 0;
        view.render(&gfx, &cfg);
        assert!(view.scene.is_none());
        view.surface.width = w;
        assert_eq!(view.hit_test(click.0, click.1), None, "cards are invisible");
        assert!(!view.handle_mouse_move(click.0, click.1), "and cannot be hovered");
        assert!(view.selected_hwnd().is_some(), "the keyboard still works");

        view.render(&gfx, &cfg);
        assert_eq!(view.hit_test(click.0, click.1), Some(1), "recovers by itself");
        view.release_session();
        assert_eq!(view.hit_test(click.0, click.1), None);
        drop(view);
        unsafe { DestroyWindow(hwnd).unwrap() };
    }

    #[test]
    fn fallback_card_text_never_repeats_itself_or_spells_out_the_badge() {
        assert_eq!(fallback_labels("Discord", "Direct Messages"), ("Discord", "Direct Messages"));
        assert_eq!(fallback_labels("Discord", "discord"), ("Discord", ""));
        assert_eq!(fallback_labels("Discord", ""), ("Discord", ""));
        assert_eq!(fallback_labels("", "Downloads"), ("Downloads", ""));
        assert_eq!(fallback_labels("", ""), ("Window", ""));
    }

    #[test]
    fn placeholder_is_freed_once_its_screenshot_has_faded_in() {
        let Some((gfx, _cfg, hwnd, mut view)) =
            settled_view(ThemePreset::SmokedObsidian, (640, 400), 1.0, 0)
        else {
            return;
        };
        for card in &view.cards {
            assert_eq!(card.capture.is_some(), !card.is_iconic);
            assert_eq!(card.placeholder.is_some(), card.is_iconic);
        }

        // A minimized window behaves the same once its kept screenshot arrives.
        let bgra = fake_window(640, 360, [250; 3], [40; 3], [60, 120, 220]);
        assert!(view.upload_card_bgra(&gfx, 3, 640, 360, &bgra));
        assert!(view.cards[3].placeholder.is_some(), "still fading");
        while view.step_animations(1.0 / 60.0) {}
        assert!(view.cards[3].capture.is_some() && view.cards[3].placeholder.is_none());
        assert!(view.cards[3].is_iconic, "it is still minimized");
        assert!(view.cards[5].placeholder.is_some(), "never captured: keeps its logo card");
        drop(view);
        unsafe { DestroyWindow(hwnd).unwrap() };
    }

    fn thumb(hwnd_raw: isize, pid: u32, bytes: usize) -> AltTabThumb {
        AltTabThumb {
            hwnd_raw,
            pid,
            size: (640, 400),
            jpeg: vec![0; bytes].into(),
        }
    }

    fn kept_handles(cache: &AltTabThumbCache) -> Vec<isize> {
        cache.thumbs.iter().map(|t| t.hwnd_raw).collect()
    }

    /// Per-pixel noise, the worst case for JPEG.
    fn noise(w: u32, h: u32) -> Vec<u8> {
        let mut seed = 0x9E37_79B9u32;
        (0..w * h * 4)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                seed as u8
            })
            .collect()
    }

    #[test]
    fn screenshots_survive_the_jpeg_round_trip_small_opaque_and_undistorted() {
        let codec = ThumbCodec::new().expect("WIC ships with Windows");
        for ((w, h), expected) in [
            ((640, 400), (640, 400)),
            ((1120, 700), (640, 400)),
            ((1120, 630), (640, 360)),
            ((800, 696), (460, 400)),
            ((320, 200), (320, 200)), // never enlarged
        ] {
            let shot = fake_window(w, h, [250, 250, 252], [40, 44, 52], [60, 120, 220]);
            let started = Instant::now();
            let (tw, th, jpeg) = codec.encode_bgra_to_jpeg(w, h, &shot, &RUNNING).unwrap();
            let encoded = started.elapsed();
            let started = Instant::now();
            let (dw, dh, bgra) = codec.decode_jpeg_to_bgra(&jpeg).unwrap();
            println!(
                "{w}x{h} -> {tw}x{th}: {} bytes, encode {encoded:?}, decode {:?}",
                jpeg.len(),
                started.elapsed()
            );
            assert_eq!(((tw, th), (dw, dh)), (expected, expected));
            assert!(jpeg.starts_with(&[0xFF, 0xD8]) && jpeg.len() < 80_000);
            assert_eq!(bgra.len(), (dw * dh * 4) as usize);
            let px = bgra.as_chunks::<4>().0;
            assert!(px.iter().all(|p| p[3] == 255), "opaque, so also premultiplied");
            // Title bar and page keep their colours, in BGR order.
            let at = |x: u32, y: u32| px[(y * dw + x) as usize];
            let near = |p: [u8; 4], c: [u8; 3]| (0..3).all(|i| p[i].abs_diff(c[i]) <= 6);
            assert!(near(at(dw / 2, 5), [221, 220, 220]), "{:?}", at(dw / 2, 5));
            assert!(near(at(dw - 6, dh - 6), [252, 250, 250]));
        }
        assert!(codec.encode_bgra_to_jpeg(10, 10, &[0; 8], &RUNNING).is_none());
        assert!(codec.decode_jpeg_to_bgra(b"not a jpeg").is_none());
    }

    #[test]
    fn unusual_screenshots_are_cropped_like_their_card_and_stay_bounded() {
        let codec = ThumbCodec::new().unwrap();
        // Left, middle and right thirds in blue, green and red; only the middle is dark at the end.
        let (w, h) = (1200u32, 300u32);
        let mut wide = Vec::new();
        for _ in 0..h {
            for x in 0..w {
                let mut px = [0, 0, 0, 255];
                px[(x * 3 / w) as usize] = 200;
                wide.extend_from_slice(&px);
            }
        }
        let (tw, th, jpeg) = codec.encode_bgra_to_jpeg(w, h, &wide, &RUNNING).unwrap();
        assert!((tw as f32 / th as f32 - MAX_CARD_ASPECT).abs() < 0.02);
        let (_, _, px) = codec.decode_jpeg_to_bgra(&jpeg).unwrap();
        let row = &px[(th / 2 * tw * 4) as usize..][..(tw * 4) as usize];
        let (first, last) = (&row[4..7], &row[row.len() - 8..row.len() - 5]);
        assert!(first[0] > 180 && first[2] < 20, "left edge comes from the left third");
        assert!(last[2] > 180 && last[0] < 20, "and the right edge from the right third");
        let blue = row.as_chunks::<4>().0.iter().filter(|p| p[0] > 100).count();
        let red = row.as_chunks::<4>().0.iter().filter(|p| p[2] > 100).count();
        assert!(blue.abs_diff(red) <= 2, "cropped evenly: {blue} and {red}");

        let tall = fake_window(400, 1000, [250; 3], [40; 3], [60, 120, 220]);
        let (tw, th, _) = codec.encode_bgra_to_jpeg(400, 1000, &tall, &RUNNING).unwrap();
        assert!((tw as f32 / th as f32 - MIN_CARD_ASPECT).abs() < 0.02);

        // Even pure noise never exceeds the limit for one window.
        let worst = codec.encode_bgra_to_jpeg(1120, 700, &noise(1120, 700), &RUNNING);
        println!("noise: {:?} bytes", worst.as_ref().map(|(_, _, j)| j.len()));
        assert!(worst.is_none_or(|(_, _, j)| j.len() <= MAX_THUMB_BYTES));
    }

    #[test]
    fn thumb_cache_keeps_the_most_recently_used_within_its_limits() {
        let mut cache = AltTabThumbCache::default();
        for hwnd in 1..=16 {
            cache.insert(thumb(hwnd, 7, 1000));
        }
        assert!(cache.lookup(1, 7).is_some(), "using one protects it");
        cache.insert(thumb(17, 7, 1000));
        cache.insert(thumb(18, 7, 1000));
        assert_eq!(cache.thumbs.len(), MAX_ALT_TAB_CARDS);
        assert!(cache.lookup(2, 7).is_none() && cache.lookup(3, 7).is_none());
        assert!(cache.lookup(1, 7).is_some());

        // A new screenshot replaces the old one instead of adding to it.
        cache.insert(thumb(18, 7, 2000));
        assert_eq!(cache.thumbs.len(), MAX_ALT_TAB_CARDS);
        assert_eq!(cache.lookup(18, 7).unwrap().jpeg.len(), 2000);

        // Sixteen screenshots of the largest allowed size stay under 0.8 MB together.
        for hwnd in 1..=16 {
            cache.insert(thumb(hwnd, 7, MAX_THUMB_BYTES));
            assert!(cache.bytes() <= MAX_THUMB_CACHE_BYTES);
        }
        assert!(cache.bytes() < 800_000);
        assert_eq!(kept_handles(&cache).last(), Some(&16));
        cache.clear();
        assert_eq!((cache.thumbs.capacity(), cache.bytes()), (0, 0));
    }

    #[test]
    fn thumb_cache_rejects_reused_handles_and_forgets_closed_windows() {
        let (window, other) = (hidden_window(), hidden_window());
        let (raw, other_raw) = (window.0 as isize, other.0 as isize);
        let pid = std::process::id();
        assert_eq!(window_pid(raw), Some(pid));

        let mut cache = AltTabThumbCache::default();
        cache.insert(thumb(raw, pid, 10));
        cache.insert(thumb(other_raw, pid + 1, 10)); // same handle, other process
        assert!(cache.get(window).is_some());
        assert!(cache.get(other).is_none(), "the handle was reused");
        assert_eq!(cache.thumbs.len(), 2);
        cache.prune();
        assert_eq!(kept_handles(&cache), [raw]);

        unsafe { DestroyWindow(window).unwrap() };
        assert!(cache.get(window).is_none());
        cache.prune();
        assert!(cache.thumbs.is_empty());
        unsafe { DestroyWindow(other).unwrap() };
    }

    /// Minimizes or restores a `hidden_window`, which has no visible pixels at any time.
    fn set_minimized(hwnd: HWND, minimized: bool) {
        unsafe {
            if minimized {
                SetWindowLongPtrW(hwnd, GWL_STYLE, (WS_POPUP | WS_MINIMIZE).0 as isize);
            } else {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            assert_eq!(IsIconic(hwnd).as_bool(), minimized);
        }
    }

    #[test]
    fn late_results_are_checked_against_the_session_and_the_window() {
        let window = hidden_window();
        let live = || AltTabCapture::live_for_test(5, window);
        let kept = || AltTabCapture {
            kept: true,
            thumb: None,
            ..live()
        };
        let mut cache = AltTabThumbCache::default();

        // Closed or turned off, or another session by now
        for session in [None, Some(4), Some(6)] {
            assert!(cache.admit(live(), session).is_none());
            assert!(cache.admit(kept(), session).is_none());
        }
        // The handle now belongs to another process.
        let recycled = |shot: AltTabCapture| AltTabCapture {
            pid: shot.pid + 1,
            ..shot
        };
        assert!(cache.admit(recycled(live()), Some(5)).is_none());
        set_minimized(window, true);
        assert!(cache.admit(recycled(kept()), Some(5)).is_none());
        assert_eq!(cache.len(), 0, "nothing rejected is ever kept");

        // An old picture only fits while the window is still minimized.
        assert!(cache.admit(kept(), Some(5)).is_some());
        set_minimized(window, false);
        assert!(cache.admit(kept(), Some(5)).is_none(), "restored meanwhile");

        // A live one is kept, also when the window was minimized right after it was taken.
        assert!(cache.admit(live(), Some(5)).is_some());
        assert_eq!(cache.len(), 1);
        cache.clear();
        set_minimized(window, true);
        assert!(cache.admit(live(), Some(5)).is_some());
        assert!(cache.get(window).is_some());

        let late = live();
        unsafe { DestroyWindow(window).unwrap() };
        assert!(cache.admit(late, Some(5)).is_none(), "closed");
    }

    #[test]
    fn windows_that_opt_out_of_capture_are_never_shown_or_kept() {
        let window = hidden_window();
        let raw = window.0 as isize;
        let mut cache = AltTabThumbCache::default();
        assert!(cache.admit(AltTabCapture::live_for_test(1, window), Some(1)).is_some());
        assert!(cache.get(window).is_some());

        assert_eq!(window_capture_permission(0), CapturePermission::Unknown);
        assert_eq!(window_capture_permission(raw), CapturePermission::Allowed);

        // The app turns its protection on after we already have a picture.
        if unsafe { SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE) }.is_err() {
            eprintln!("skipped: this Windows build cannot exclude windows from capture");
            unsafe { DestroyWindow(window).unwrap() };
            return;
        }
        assert_eq!(window_capture_permission(raw), CapturePermission::Protected);
        assert!(cache.get(window).is_none());
        assert!(cache.admit(AltTabCapture::live_for_test(1, window), Some(1)).is_none());
        cache.prune();
        assert_eq!(cache.len(), 0);
        run_alt_tab_capture(1, Vec::new(), vec![(0, raw)], &RUNNING, |_| {
            panic!("a protected window was captured")
        });

        // Turning protection on after upload also drops the already-uploaded GPU texture and
        // restores the fallback card so the switcher cannot keep showing protected pixels.
        if let Some((gfx, _cfg, host, mut view)) =
            settled_view(ThemePreset::SmokedObsidian, (640, 400), 1.0, 0)
        {
            let allowed = hidden_window();
            let entry = AltTabWindowEntry {
                hwnd: allowed,
                title: "Vault".into(),
                app_name: "KeePass".into(),
                exe_path: String::new(),
                icon: Some(RawIcon {
                    width: 4,
                    height: 4,
                    bgra: vec![220, 140, 90, 255].repeat(16),
                }),
                is_iconic: false,
                cached_size: None,
            };
            view.open_session(&gfx, vec![entry], 0, false);
            let shot = fake_window(640, 400, [240; 3], [40; 3], [60, 120, 220]);
            assert!(view.upload_card_bgra(&gfx, 0, 640, 400, &shot));
            view.cards[0].placeholder = None;
            assert!(!view.drop_protected_captures(&gfx, false));
            assert!(view.cards[0].capture.is_some());

            if unsafe { SetWindowDisplayAffinity(allowed, WDA_EXCLUDEFROMCAPTURE) }.is_ok() {
                assert!(view.drop_protected_captures(&gfx, false));
                assert!(view.cards[0].capture.is_none(), "GPU screenshot must be dropped");
                assert!(view.cards[0].placeholder.is_some(), "fallback card must be repainted");
            }
            drop(view);
            unsafe {
                let _ = DestroyWindow(allowed);
                let _ = DestroyWindow(host);
            }
        }
        unsafe { DestroyWindow(window).unwrap() };
    }

    #[test]
    fn cancelling_stops_jpeg_work_at_the_next_step() {
        // Between two quality attempts
        let cancel = AtomicBool::new(false);
        let mut tried = Vec::new();
        let result = encode_within_limit(&cancel, |quality| {
            tried.push(quality);
            cancel.store(true, Ordering::Release);
            Some(vec![0; MAX_THUMB_BYTES + 1])
        });
        assert!(result.is_none());
        assert_eq!(tried, [THUMB_QUALITIES[0]], "no second attempt");

        // Not cancelled, it walks down until the result fits.
        let mut tried = Vec::new();
        let result = encode_within_limit(&RUNNING, |quality| {
            tried.push(quality);
            Some(vec![0; MAX_THUMB_BYTES + 2 - tried.len()])
        });
        assert_eq!(result.map(|j| j.len()), Some(MAX_THUMB_BYTES));
        assert_eq!(tried, THUMB_QUALITIES[..2]);

        // Before any work on the screenshot
        let codec = ThumbCodec::new().unwrap();
        let shot = fake_window(640, 400, [250; 3], [40; 3], [60, 120, 220]);
        assert!(codec.encode_bgra_to_jpeg(640, 400, &shot, &cancel).is_none());

        // Between two kept screenshots
        let cancel = AtomicBool::new(false);
        let kept = vec![(0, keep(640, 400, &shot)), (1, keep(640, 400, &shot))];
        let mut delivered = Vec::new();
        run_alt_tab_capture(1, kept, Vec::new(), &cancel, |s| {
            delivered.push(s.idx);
            cancel.store(true, Ordering::Release);
            true
        });
        assert_eq!(delivered, [0]);
    }

    /// What the capture worker keeps for a window with this screenshot.
    fn keep(w: u32, h: u32, bgra: &[u8]) -> AltTabThumb {
        let (tw, th, jpeg) = ThumbCodec::new()
            .unwrap()
            .encode_bgra_to_jpeg(w, h, bgra, &RUNNING)
            .unwrap();
        AltTabThumb {
            hwnd_raw: 1,
            pid: 1,
            size: (tw, th),
            jpeg: jpeg.into(),
        }
    }

    #[test]
    fn worker_delivers_kept_screenshots_even_when_every_window_is_minimized() {
        let page = [250u8, 250, 252];
        let kept = || {
            let shot = fake_window(1120, 630, page, [40; 3], [60, 120, 220]);
            let mut broken = keep(1120, 630, &shot);
            broken.jpeg = vec![1, 2, 3].into();
            vec![(5, keep(1120, 630, &shot)), (2, broken), (3, keep(1120, 630, &shot))]
        };
        let mut shots = Vec::new();
        run_alt_tab_capture(9, kept(), Vec::new(), &AtomicBool::new(false), |s| {
            shots.push(s);
            true
        });
        let order: Vec<_> = shots.iter().map(|s| (s.generation, s.idx)).collect();
        assert_eq!(order, [(9, 5), (9, 3)], "a broken one is skipped");
        let shot = &shots[0];
        assert_eq!((shot.width, shot.height), (640, 360));
        assert!(shot.thumb.is_none(), "an old picture is never kept as a new one");

        // The badge sits in the bottom right corner and changes nothing else.
        let px = |x: u32, y: u32| shot.bgra[((y * shot.width + x) * 4) as usize];
        assert!(px(640 - 27, 360 - 33) < 60, "disc");
        assert!(px(640 - 27, 360 - 25) > 180, "dash");
        assert!(px(640 - 3, 360 - 3) > 240 && px(640 - 48, 360 - 27) > 240);
        assert!(shot.bgra.as_chunks::<4>().0.iter().all(|p| p[3] == 255));

        run_alt_tab_capture(9, kept(), Vec::new(), &AtomicBool::new(true), |_| {
            panic!("cancelled before it started")
        });
        let mut delivered = 0;
        run_alt_tab_capture(9, kept(), Vec::new(), &AtomicBool::new(false), |_| {
            delivered += 1;
            false
        });
        assert_eq!(delivered, 1, "stops once nobody listens");
    }

    #[test]
    fn minimized_card_opens_in_the_shape_of_its_kept_screenshot() {
        let Some((gfx, cfg, hwnd, mut view)) =
            settled_view(ThemePreset::SmokedObsidian, (640, 400), 1.0, 0)
        else {
            return;
        };
        let mut entries = fake_entries();
        entries[3].cached_size = Some((460, 400));
        view.open_session(&gfx, entries, 3, cfg.is_liquid_glass());
        let before = view.cards[3].card_aspect;
        assert!((before - 1.15).abs() < 0.01);
        assert_eq!(view.cards[5].card_aspect, DEFAULT_CARD_ASPECT);
        assert!(view.upload_card_bgra(&gfx, 3, 460, 400, &[90; 460 * 400 * 4]));
        assert_eq!(view.cards[3].card_aspect, before, "no jump when it arrives");
        drop(view);
        unsafe { DestroyWindow(hwnd).unwrap() };
    }

    /// Sizes and timings for the windows that are open right now. Prints no titles or contents.
    #[test]
    #[ignore = "captures the open windows in memory; prints sizes and timings"]
    fn measure_kept_screenshots_of_open_windows() {
        let codec = ThumbCodec::new().unwrap();
        let open: Vec<_> = crate::shell::windows::enumerate_running_windows()
            .into_iter()
            .take(MAX_ALT_TAB_CARDS)
            .enumerate()
            .map(|(idx, w)| (idx, w.hwnd.0 as isize))
            .collect();
        let hwnds = || open.iter().map(|&(_, raw)| HWND(raw as *mut _));
        println!(
            "{} windows, {} minimized, {} hung, {} Chromium",
            open.len(),
            hwnds().filter(|&h| unsafe { IsIconic(h).as_bool() }).count(),
            hwnds().filter(|&h| unsafe { IsHungAppWindow(h).as_bool() }).count(),
            hwnds().filter(|&h| is_chromium_window_class(&window_class_name(h))).count(),
        );
        let mut cache = AltTabThumbCache::default();
        run_alt_tab_capture(1, Vec::new(), open, &AtomicBool::new(false), |shot| {
            let started = Instant::now();
            codec.encode_bgra_to_jpeg(shot.width, shot.height, &shot.bgra, &RUNNING);
            let encoded = started.elapsed();
            let Some(thumb) = shot.thumb else {
                println!("#{}: {}x{}, not kept", shot.idx, shot.width, shot.height);
                return true;
            };
            let started = Instant::now();
            codec.decode_jpeg_to_bgra(&thumb.jpeg).unwrap();
            println!(
                "#{}: {}x{} -> {:?}, {} bytes, encode {encoded:?}, decode {:?}",
                shot.idx,
                shot.width,
                shot.height,
                thumb.size,
                thumb.jpeg.len(),
                started.elapsed()
            );
            cache.insert(thumb);
            true
        });
        println!("{} kept, {} bytes", cache.thumbs.len(), cache.bytes());
        assert!(cache.bytes() <= MAX_THUMB_CACHE_BYTES);
    }

    #[test]
    fn rendered_scene_has_an_opaque_card_and_a_seamless_shadow() {
        for theme in [ThemePreset::SmokedObsidian, ThemePreset::LiquidGlass] {
            // The minimized card: fallback cards must be opaque in both themes.
            let (w, h) = (960u32, 540u32);
            let Some((gfx, mut cfg, hwnd, mut view)) = settled_view(theme, (w, h), 1.0, 3) else {
                return;
            };
            cfg.alt_tab_3d_reflections = false;
            view.cards.drain(4..);
            view.cards.drain(..3);
            view.select_index(0);
            view.scroll_spring.snap(0.0);
            view.render(&gfx, &cfg);

            let scene = view.scene.as_ref().unwrap();
            let (_, _, px) = read_texture(&gfx.d3d_device, &gfx.d3d_context, &scene.texture);
            let alpha = |x: f32, y: f32| px[((y as u32 * w + x as u32) * 4 + 3) as usize];
            let (pose, card_h) = (view.card_pose(0), view.card_h_world());
            let aspect = view.cards[0].card_aspect;
            let bounds = |margin: f32| {
                project_card_bounds(
                    &pose,
                    w as f32,
                    h as f32,
                    card_h * (aspect + margin * 2.0),
                    card_h * (1.0 + margin * 2.0),
                )
            };
            let (card, shadow) = (bounds(0.0), bounds(SHADOW_MARGIN));
            let (cx, cy) = ((card.left + card.right) * 0.5, (card.top + card.bottom) * 0.5);

            assert_eq!(alpha(cx, cy), 255, "{theme:?}: card must be opaque");
            assert_eq!(alpha(2.0, 2.0), 0);
            // Darkest at the card, gone before the shadow quad ends on every side.
            assert!(alpha(cx, card.bottom + 3.0) > 60);
            for (x, y) in [
                (cx, shadow.top + 1.0),
                (cx, shadow.bottom - 2.0),
                (shadow.left + 1.0, cy),
                (shadow.right - 2.0, cy),
            ] {
                assert!(alpha(x, y) <= 2, "{theme:?}: shadow seam at {x},{y}");
            }
            let below: Vec<u8> = (card.bottom as u32 + 3..shadow.bottom as u32)
                .map(|y| alpha(cx, y as f32))
                .collect();
            assert!(below.windows(2).all(|p| p[1] <= p[0]), "{below:?}");
            drop(view);
            unsafe { DestroyWindow(hwnd).unwrap() };
        }
    }

    // ------------------------------------------------------------------------
    // Offscreen rendering helpers
    // ------------------------------------------------------------------------

    fn hidden_window() -> HWND {
        unsafe {
            CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                0,
                0,
                2,
                2,
                None,
                None,
                None,
                None,
            )
            .unwrap()
        }
    }

    fn read_texture(
        device: &ID3D11Device,
        ctx: &ID3D11DeviceContext,
        tex: &ID3D11Texture2D,
    ) -> (u32, u32, Vec<u8>) {
        unsafe {
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            tex.GetDesc(&mut desc);
            desc.Usage = D3D11_USAGE_STAGING;
            desc.BindFlags = 0;
            desc.MiscFlags = 0;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            let mut staging = None;
            device
                .CreateTexture2D(&desc, None, Some(&mut staging))
                .unwrap();
            let staging = staging.unwrap();
            ctx.CopyResource(&staging, tex);
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            ctx.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut map))
                .unwrap();
            let row_len = desc.Width as usize * 4;
            let mut out = Vec::with_capacity(row_len * desc.Height as usize);
            for y in 0..desc.Height as usize {
                let row = map.pData.cast::<u8>().add(y * map.RowPitch as usize);
                out.extend_from_slice(std::slice::from_raw_parts(row, row_len));
            }
            ctx.Unmap(&staging, 0);
            (desc.Width, desc.Height, out)
        }
    }

    fn read_frame(gfx: &GfxContext, view: &AltTab3DView) -> (u32, u32, Vec<u8>) {
        let frame: ID3D11Texture2D = unsafe { view.surface.swapchain.GetBuffer(0).unwrap() };
        read_texture(&gfx.d3d_device, &gfx.d3d_context, &frame)
    }

    /// Stand-in for a captured window: title bar plus rows of "text" on a light or dark page.
    fn fake_window(w: u32, h: u32, page: [u8; 3], ink: [u8; 3], accent: [u8; 3]) -> Vec<u8> {
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                let sidebar = x < w / 5;
                let text_row = y > 80 && (y / 9) % 3 == 0;
                let glyph = (x * 7 + (y / 27) * 13) % 11 < 6 && (x / 3) % 2 == 0;
                let line_end = w / 5 + 40 + ((y / 27) * 97) % (w / 2) + w / 6;
                let c = if y < 34 {
                    page.map(|c| (c as f32 * 0.88) as u8)
                } else if sidebar {
                    if text_row && x > 24 && x < w / 7 {
                        accent
                    } else {
                        page.map(|c| (c as f32 * 0.95) as u8)
                    }
                } else if y > 54 && y < 78 && x > w / 5 + 40 && x < w / 2 {
                    accent
                } else if text_row && glyph && x > w / 5 + 40 && x < line_end {
                    ink
                } else {
                    page
                };
                out.extend_from_slice(&[c[2], c[1], c[0], 255]);
            }
        }
        out
    }

    fn fake_icon(rgb: [u8; 3]) -> RawIcon {
        let mut bgra = Vec::with_capacity(48 * 48 * 4);
        for y in 0..48i32 {
            for x in 0..48i32 {
                let (dx, dy) = ((x - 24).abs() as f32, (y - 24).abs() as f32);
                let (qx, qy) = ((dx - 11.0).max(0.0), (dy - 11.0).max(0.0));
                let a = (12.5 - (qx * qx + qy * qy).sqrt()).clamp(0.0, 1.0);
                let ring = ((dx * dx + dy * dy).sqrt() - 9.0).abs() < 2.5;
                for c in [rgb[2], rgb[1], rgb[0]] {
                    let c = if ring { 245.0 } else { c as f32 };
                    bgra.push((c * a) as u8);
                }
                bgra.push((a * 255.0) as u8);
            }
        }
        RawIcon {
            width: 48,
            height: 48,
            bgra,
        }
    }

    fn fake_entries() -> Vec<AltTabWindowEntry> {
        [
            ("Pull requests, review queue", "chrome", [66, 133, 244], false),
            ("alt_tab_3d.rs - ChalzDock - Visual Studio Code", "Code", [40, 120, 210], false),
            ("Q3 planning notes", "Notion", [200, 200, 205], false),
            ("Direct Messages", "Discord", [88, 101, 242], true),
            ("Focus playlist", "Spotify", [30, 215, 96], false),
            ("Downloads", "explorer", [250, 190, 60], true),
            ("Terminal", "WindowsTerminal", [90, 90, 100], false),
        ]
        .into_iter()
        .map(|(title, app, rgb, is_iconic)| AltTabWindowEntry {
            hwnd: HWND::default(),
            title: title.to_string(),
            app_name: app.to_string(),
            exe_path: String::new(),
            icon: Some(fake_icon(rgb)),
            is_iconic,
            cached_size: None,
        })
        .collect()
    }

    fn upload_fake_captures(gfx: &GfxContext, view: &mut AltTab3DView) {
        for (idx, (w, h), page, ink, accent) in [
            (0, (1120, 630), [250, 250, 252], [40, 44, 52], [60, 120, 220]),
            (1, (1120, 630), [30, 31, 36], [190, 200, 215], [220, 160, 90]),
            (2, (900, 700), [252, 252, 250], [60, 58, 54], [180, 90, 80]),
            (4, (1120, 640), [18, 18, 18], [170, 170, 170], [30, 215, 96]),
            (6, (1100, 620), [12, 12, 14], [120, 220, 150], [120, 160, 230]),
        ] {
            let bgra = fake_window(w, h, page, ink, accent);
            assert!(view.upload_card_bgra(gfx, idx, w, h, &bgra));
        }
    }

    /// Composites the premultiplied frame over a colourful wallpaper and writes a PNG.
    fn save_png(gfx: &GfxContext, view: &AltTab3DView, name: &str) {
        let (w, h, frame) = read_frame(gfx, view);
        let mut pixels = Vec::with_capacity(frame.len());
        for (i, src) in frame.as_chunks::<4>().0.iter().enumerate() {
            let x = (i as u32 % w) as f32 / w as f32;
            let y = (i as u32 / w) as f32 / h as f32;
            let wallpaper = [
                190.0 - 70.0 * y + 30.0 * x,
                110.0 + 60.0 * (1.0 - y),
                70.0 + 130.0 * x * (1.0 - 0.4 * y),
            ];
            let through = 1.0 - src[3] as f32 / 255.0;
            for c in 0..3 {
                pixels.push((src[c] as f32 + wallpaper[c] * through).min(255.0) as u8);
            }
            pixels.push(255);
        }
        unsafe {
            let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
            let path = wide_null(&dir.join(name).to_string_lossy());
            let stream = gfx.wic.CreateStream().unwrap();
            stream
                .InitializeFromFilename(PCWSTR(path.as_ptr()), GENERIC_WRITE.0)
                .unwrap();
            let encoder = gfx
                .wic
                .CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())
                .unwrap();
            encoder.Initialize(&stream, WICBitmapEncoderNoCache).unwrap();
            let mut target = None;
            encoder
                .CreateNewFrame(&mut target, std::ptr::null_mut())
                .unwrap();
            let target = target.unwrap();
            target.Initialize(None).unwrap();
            target.SetSize(w, h).unwrap();
            let mut format = GUID_WICPixelFormat32bppBGRA;
            target.SetPixelFormat(&mut format).unwrap();
            target.WritePixels(h, w * 4, &pixels).unwrap();
            target.Commit().unwrap();
            encoder.Commit().unwrap();
        }
    }

    /// Uses the shader as it is on disk, so visual tuning needs no rebuild.
    fn reload_pixel_shader(gfx: &GfxContext, view: &mut AltTab3DView) {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/gfx/shaders/alt_tab_3d.hlsl");
        let source = std::fs::read_to_string(path).unwrap();
        unsafe {
            let blob = compile_shader(&source, s!("PSMain"), s!("ps_5_0")).unwrap();
            let bytes = std::slice::from_raw_parts(
                blob.GetBufferPointer() as *const u8,
                blob.GetBufferSize(),
            );
            let mut ps = None;
            gfx.d3d_device
                .CreatePixelShader(bytes, None, Some(&mut ps))
                .unwrap();
            view.ps = ps.unwrap();
        }
    }

    fn write_previews(theme: ThemePreset, theme_name: &str) {
        for (name, size, dpi, select) in [
            ("1080p", (1920, 1040), 1.0, 1),
            ("minimized", (1920, 1040), 1.0, 3),
            ("laptop", (1366, 728), 1.0, 2),
            ("short", (1366, 728), 2.0, 1),
        ] {
            let (gfx, cfg, hwnd, mut view) = settled_view(theme, size, dpi, select).unwrap();
            reload_pixel_shader(&gfx, &mut view);
            // Both swapchain buffers must hold the settled frame before reading one back.
            view.render(&gfx, &cfg);
            view.render(&gfx, &cfg);
            save_png(&gfx, &view, &format!("alt-tab-preview-{theme_name}-{name}.png"));
            if name == "minimized" {
                // The same windows once their screenshots were kept
                let mail = fake_window(1120, 630, [250, 250, 252], [40, 44, 52], [88, 101, 242]);
                let files = fake_window(900, 700, [30, 31, 36], [190, 200, 215], [250, 190, 60]);
                let kept = vec![(3, keep(1120, 630, &mail)), (5, keep(900, 700, &files))];
                run_alt_tab_capture(1, kept, Vec::new(), &AtomicBool::new(false), |s| {
                    view.upload_card_bgra(&gfx, s.idx, s.width, s.height, &s.bgra)
                });
                while view.step_animations(1.0 / 60.0) {}
                view.render(&gfx, &cfg);
                view.render(&gfx, &cfg);
                save_png(&gfx, &view, &format!("alt-tab-preview-{theme_name}-kept.png"));
            }
            if name == "1080p" {
                // Mid-step, with a side card hovered
                view.handle_mouse_move(size.0 as f32 * 0.12, size.1 as f32 * 0.5);
                view.step_selection(1);
                for _ in 0..4 {
                    view.step_animations(1.0 / 60.0);
                }
                view.render(&gfx, &cfg);
                view.render(&gfx, &cfg);
                save_png(&gfx, &view, &format!("alt-tab-preview-{theme_name}-moving.png"));
            }
            drop(view);
            unsafe { DestroyWindow(hwnd).unwrap() };
        }
    }

    /// Writes `target/alt-tab-preview-*.png` for visual review:
    /// `cargo test alt_tab_png -- --ignored`
    #[test]
    #[ignore = "needs a GPU; writes PNGs for visual review"]
    fn render_obsidian_alt_tab_png() {
        write_previews(ThemePreset::SmokedObsidian, "obsidian");
    }

    #[test]
    #[ignore = "needs a GPU; writes PNGs for visual review"]
    fn render_liquid_alt_tab_png() {
        write_previews(ThemePreset::LiquidGlass, "liquid");
    }

    /// Spams Tab at full size and checks that the settled frame always comes back bit-identical,
    /// which stray tile corruption would break: `cargo test alt_tab_stress -- --ignored`
    #[test]
    #[ignore = "needs a GPU; takes a while"]
    fn alt_tab_stress_frames_stay_bit_identical() {
        for theme in [ThemePreset::SmokedObsidian, ThemePreset::LiquidGlass] {
            let (gfx, cfg, hwnd, mut view) =
                settled_view(theme, (1366, 728), 1.0, 1).unwrap();
            let settled_frame = |view: &mut AltTab3DView| {
                view.render(&gfx, &cfg);
                view.render(&gfx, &cfg);
                read_frame(&gfx, view).2
            };
            let reference = settled_frame(&mut view);
            let mut frames = 0;
            let started = Instant::now();
            for round in 0..20 {
                // One full lap ends on the starting card
                for _ in 0..view.cards.len() {
                    view.step_selection(if round % 2 == 0 { 1 } else { -1 });
                    for _ in 0..3 {
                        view.step_animations(1.0 / 60.0);
                        view.render(&gfx, &cfg);
                        frames += 1;
                    }
                }
                while view.step_animations(1.0 / 60.0) {
                    view.render(&gfx, &cfg);
                    frames += 1;
                }
                let now = settled_frame(&mut view);
                let differing = now.iter().zip(&reference).filter(|(a, b)| a != b).count();
                assert_eq!(differing, 0, "{theme:?} round {round}");
            }
            println!(
                "{theme:?}: {frames} moving frames in {:?}, 20 settled frames identical",
                started.elapsed()
            );
            drop(view);
            unsafe { DestroyWindow(hwnd).unwrap() };
        }
    }
}