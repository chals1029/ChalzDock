use crate::config::{AppConfig, ThemePreset};
use windows::core::{s, w, Interface, Result};
use windows::Win32::Foundation::{BOOL, HMODULE, HWND};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_COMPOSITE_MODE_SOURCE_OVER,
    D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED,
    D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
    D2D_SIZE_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap1, ID2D1Device, ID2D1DeviceContext, ID2D1Effect, ID2D1Factory1,
    ID2D1Geometry, ID2D1Image, ID2D1LinearGradientBrush, ID2D1SolidColorBrush, ID2D1StrokeStyle,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL,
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1,
    D2D1_BUFFER_PRECISION_8BPC_UNORM, D2D1_CAP_STYLE_ROUND,
    D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED, D2D1_COLOR_SPACE_SRGB, D2D1_DASH_STYLE_SOLID,
    D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_DRAW_TEXT_OPTIONS_NONE,
    D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_GAUSSIANBLUR_PROP_BORDER_MODE, D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION,
    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_INTERPOLATION_MODE_LINEAR,
    D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_LINE_JOIN_ROUND, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES1,
    D2D1_STROKE_TRANSFORM_TYPE_NORMAL, D2D1_SWEEP_DIRECTION_CLOCKWISE,
    D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE, CLSID_D2D1GaussianBlur,
};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
    DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMWA_SYSTEMBACKDROP_TYPE,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGIDevice, IDXGIDevice3, IDXGIFactory2, IDXGISurface, IDXGISwapChain1, DXGI_SCALING_STRETCH,
    DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnLoad,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::Controls::MARGINS;

/// Shared GPU graphics context (one per process, reused across Dock, Dynamic Island, Start, Spotlight).
pub struct GfxContext {
    pub d3d_device: ID3D11Device,
    pub dxgi_factory: IDXGIFactory2,
    pub d2d_factory: ID2D1Factory1,
    pub d2d_device: ID2D1Device,
    pub dcomp_device: IDCompositionDevice,
    pub dwrite: IDWriteFactory,
    pub wic: IWICImagingFactory,
}

impl GfxContext {
    pub fn new() -> Result<Self> {
        unsafe {
            let mut d3d_device = None;
            let feature_levels = [D3D_FEATURE_LEVEL_11_0];
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&feature_levels),
                D3D11_SDK_VERSION,
                Some(&mut d3d_device),
                None,
                None,
            )?;
            let d3d_device = d3d_device.unwrap();
            let dxgi_device: IDXGIDevice = d3d_device.cast()?;
            let adapter = dxgi_device.GetAdapter()?;
            let dxgi_factory: IDXGIFactory2 = adapter.GetParent()?;

            let d2d_factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d2d_device = d2d_factory.CreateDevice(&dxgi_device)?;
            let dcomp_device: IDCompositionDevice = DCompositionCreateDevice(&dxgi_device)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let wic: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;

            Ok(Self {
                d3d_device,
                dxgi_factory,
                d2d_factory,
                d2d_device,
                dcomp_device,
                dwrite,
                wic,
            })
        }
    }

    /// Asks DXGI to release temporary GPU/staging allocations after dropping idle popup surfaces.
    pub fn trim(&self) {
        unsafe {
            if let Ok(dxgi3) = self.d3d_device.cast::<IDXGIDevice3>() {
                dxgi3.Trim();
            }
            let _ = self.dcomp_device.Commit();
        }
    }

    pub fn create_text_format(
        &self,
        size: f32,
        weight: FontWeight,
        align: TextAlign,
        wrap: bool,
    ) -> Result<IDWriteTextFormat> {
        unsafe {
            let dw_weight: DWRITE_FONT_WEIGHT = match weight {
                FontWeight::Normal => DWRITE_FONT_WEIGHT_NORMAL,
                FontWeight::SemiBold => DWRITE_FONT_WEIGHT_SEMI_BOLD,
                FontWeight::Bold => DWRITE_FONT_WEIGHT_BOLD,
            };
            let fmt = self.dwrite.CreateTextFormat(
                w!("Segoe UI Variable Display"),
                None,
                dw_weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("en-us"),
            )?;
            let ta = match align {
                TextAlign::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                TextAlign::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                TextAlign::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            };
            fmt.SetTextAlignment(ta)?;
            fmt.SetParagraphAlignment(if wrap {
                DWRITE_PARAGRAPH_ALIGNMENT_NEAR
            } else {
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER
            })?;
            fmt.SetWordWrapping(if wrap {
                DWRITE_WORD_WRAPPING_WRAP
            } else {
                DWRITE_WORD_WRAPPING_NO_WRAP
            })?;
            let trimming = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                delimiter: 0,
                delimiterCount: 0,
            };
            let ellipsis = self.dwrite.CreateEllipsisTrimmingSign(&fmt)?;
            fmt.SetTrimming(&trimming, &ellipsis)?;
            Ok(fmt)
        }
    }

    /// Decodes an in-memory PNG/JPEG/ICO byte slice directly into a GPU `ID2D1Bitmap1`.
    pub fn load_bitmap_from_bytes(
        &self,
        dc: &ID2D1DeviceContext,
        bytes: &[u8],
    ) -> Result<ID2D1Bitmap1> {
        unsafe {
            let stream = self.wic.CreateStream()?;
            stream.InitializeFromMemory(bytes)?;
            let decoder = self.wic.CreateDecoderFromStream(
                &stream,
                std::ptr::null(),
                WICDecodeMetadataCacheOnLoad,
            )?;
            let frame = decoder.GetFrame(0)?;
            let converter = self.wic.CreateFormatConverter()?;
            converter.Initialize(
                &frame,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )?;
            dc.CreateBitmapFromWicBitmap(&converter, None)
        }
    }

    /// Creates a GPU `ID2D1Bitmap1` from raw premultiplied BGRA pixels.
    pub fn load_bitmap_from_bgra(
        &self,
        dc: &ID2D1DeviceContext,
        width: u32,
        height: u32,
        bgra: &[u8],
    ) -> Result<ID2D1Bitmap1> {
        unsafe {
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            };
            dc.CreateBitmap(
                windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U { width, height },
                Some(bgra.as_ptr() as *const _),
                width * 4,
                &props,
            )
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum FontWeight {
    Normal,
    SemiBold,
    #[allow(dead_code)]
    Bold,
}

#[derive(Debug, Clone, Copy)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackdropMode {
    None,
    SmokedAcrylic,
    LiquidGlass,
}

pub fn backdrop_mode_for(cfg: &AppConfig) -> BackdropMode {
    if !cfg.acrylic_backdrop {
        BackdropMode::None
    } else {
        match cfg.theme {
            ThemePreset::SmokedObsidian => BackdropMode::SmokedAcrylic,
            ThemePreset::LiquidGlass => BackdropMode::LiquidGlass,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceRole {
    DockCapsule,
    IslandPill,
    ControlCenterTray,
    DenseOverlay,
}

#[derive(Debug, Clone, Copy)]
pub struct ThemeTokens {
    pub is_liquid: bool,
    pub text_primary: (f32, f32, f32, f32),
    pub text_secondary: (f32, f32, f32, f32),
    pub text_muted: (f32, f32, f32, f32),
    pub divider: (f32, f32, f32, f32),
    pub recessed_well: (f32, f32, f32, f32),
    pub recessed_rim: (f32, f32, f32, f32),
    pub hover_fill: (f32, f32, f32, f32),
    pub hover_rim: (f32, f32, f32, f32),
    pub active_pill_fill: (f32, f32, f32, f32),
    pub active_pill_rim: (f32, f32, f32, f32),
}

impl ThemeTokens {
    pub fn from_config(cfg: &AppConfig) -> Self {
        if cfg.is_liquid_glass() {
            Self {
                is_liquid: true,
                text_primary: (1.0, 1.0, 1.0, 1.0),
                text_secondary: (0.90, 0.94, 0.99, 0.94),
                text_muted: (0.76, 0.82, 0.90, 0.88),
                divider: (1.0, 1.0, 1.0, 0.16),
                recessed_well: (0.05, 0.08, 0.14, 0.44),
                recessed_rim: (1.0, 1.0, 1.0, 0.24),
                hover_fill: (1.0, 1.0, 1.0, 0.18),
                hover_rim: (1.0, 1.0, 1.0, 0.36),
                active_pill_fill: (1.0, 1.0, 1.0, 0.24),
                active_pill_rim: (1.0, 1.0, 1.0, 0.44),
            }
        } else {
            Self {
                is_liquid: false,
                text_primary: (0.96, 0.97, 0.99, 0.98),
                text_secondary: (0.80, 0.84, 0.90, 0.92),
                text_muted: (0.62, 0.66, 0.74, 0.88),
                divider: (1.0, 1.0, 1.0, 0.10),
                recessed_well: (0.03, 0.035, 0.05, 0.82),
                recessed_rim: (1.0, 1.0, 1.0, 0.12),
                hover_fill: (1.0, 1.0, 1.0, 0.10),
                hover_rim: (1.0, 1.0, 1.0, 0.16),
                active_pill_fill: (1.0, 1.0, 1.0, 0.17),
                active_pill_rim: (1.0, 1.0, 1.0, 0.22),
            }
        }
    }
}

/// Hardware-accelerated DirectComposition surface bound to a `WS_EX_NOREDIRECTIONBITMAP` HWND.
pub struct CompositionSurface {
    pub width: u32,
    pub height: u32,
    pub dpi_scale: f32,
    pub swapchain: IDXGISwapChain1,
    pub dc: ID2D1DeviceContext,
    blur_dc: ID2D1DeviceContext,
    d2d_factory: ID2D1Factory1,
    solid_brush: ID2D1SolidColorBrush,
    blur_brush: ID2D1SolidColorBrush,
    lg_panel_fill: ID2D1LinearGradientBrush,
    lg_capsule_fill: ID2D1LinearGradientBrush,
    lg_rim_stroke: ID2D1LinearGradientBrush,
    pub _target: IDCompositionTarget,
    pub _visual: IDCompositionVisual,
    blur_effect: Option<ID2D1Effect>,
}

impl CompositionSurface {
    pub fn new(gfx: &GfxContext, hwnd: HWND, width: u32, height: u32, dpi_scale: f32) -> Result<Self> {
        let width = width.max(2);
        let height = height.max(2);
        unsafe {
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: width,
                Height: height,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                Stereo: false.into(),
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                Flags: 0,
            };

            let swapchain = gfx
                .dxgi_factory
                .CreateSwapChainForComposition(&gfx.d3d_device, &desc, None)?;

            let dc = gfx
                .d2d_device
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let blur_dc = gfx
                .d2d_device
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            dc.SetDpi(96.0 * dpi_scale, 96.0 * dpi_scale);
            blur_dc.SetDpi(96.0 * dpi_scale, 96.0 * dpi_scale);

            let white = D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 1.0,
            };
            let solid_brush = dc.CreateSolidColorBrush(&white, None)?;
            let blur_brush = blur_dc.CreateSolidColorBrush(&white, None)?;

            let lg_panel_fill = create_linear_gradient_brush(
                &dc,
                &[
                    stop(0.00, 0.92, 0.95, 1.0, 0.16),
                    stop(0.50, 0.14, 0.18, 0.26, 0.24),
                    stop(1.00, 0.85, 0.92, 1.0, 0.10),
                ],
            )?;
            let lg_capsule_fill = create_linear_gradient_brush(
                &dc,
                &[
                    stop(0.00, 0.96, 0.98, 1.0, 0.22),
                    stop(0.52, 0.14, 0.18, 0.26, 0.24),
                    stop(1.00, 0.88, 0.94, 1.0, 0.14),
                ],
            )?;
            let lg_rim_stroke = create_linear_gradient_brush(
                &dc,
                &[
                    stop(0.00, 1.0, 1.0, 1.0, 0.65),
                    stop(0.35, 0.94, 0.97, 1.0, 0.28),
                    stop(0.70, 0.90, 0.95, 1.0, 0.18),
                    stop(1.00, 0.96, 0.98, 1.0, 0.44),
                ],
            )?;

            let target = gfx.dcomp_device.CreateTargetForHwnd(hwnd, true)?;
            let visual = gfx.dcomp_device.CreateVisual()?;
            visual.SetContent(&swapchain)?;
            target.SetRoot(&visual)?;
            gfx.dcomp_device.Commit()?;

            let blur_effect = dc.CreateEffect(&CLSID_D2D1GaussianBlur).ok();

            let mut surface = Self {
                width,
                height,
                dpi_scale,
                swapchain,
                dc,
                blur_dc,
                d2d_factory: gfx.d2d_factory.clone(),
                solid_brush,
                blur_brush,
                lg_panel_fill,
                lg_capsule_fill,
                lg_rim_stroke,
                _target: target,
                _visual: visual,
                blur_effect,
            };
            surface.bind_backbuffer()?;
            Ok(surface)
        }
    }

    fn bind_backbuffer(&mut self) -> Result<()> {
        unsafe {
            let surface: IDXGISurface = self.swapchain.GetBuffer(0)?;
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0 * self.dpi_scale,
                dpiY: 96.0 * self.dpi_scale,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..Default::default()
            };
            let bitmap = self.dc.CreateBitmapFromDxgiSurface(&surface, Some(&props))?;
            self.dc.SetTarget(&bitmap);
            Ok(())
        }
    }

    pub fn resize(&mut self, width: u32, height: u32, dpi_scale: f32) -> Result<()> {
        let width = width.max(2);
        let height = height.max(2);
        if self.width == width && self.height == height && (self.dpi_scale - dpi_scale).abs() < 0.01 {
            return Ok(());
        }
        unsafe {
            self.dc.SetTarget(None);
            self.swapchain
                .ResizeBuffers(2, width, height, DXGI_FORMAT_B8G8R8A8_UNORM, Default::default())?;
            self.width = width;
            self.height = height;
            self.dpi_scale = dpi_scale;
            self.dc.SetDpi(96.0 * dpi_scale, 96.0 * dpi_scale);
            self.bind_backbuffer()?;
        }
        Ok(())
    }

    pub fn begin_draw(&self) {
        unsafe {
            self.dc.BeginDraw();
            self.dc.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));
        }
    }

    pub fn end_draw(&self) {
        unsafe {
            let _ = self.dc.EndDraw(None, None);
            let _ = self.swapchain.Present(1, Default::default());
        }
    }

    pub fn brush(&self, r: f32, g: f32, b: f32, a: f32) -> Option<ID2D1SolidColorBrush> {
        unsafe {
            self.solid_brush.SetColor(&D2D1_COLOR_F { r, g, b, a });
        }
        Some(self.solid_brush.clone())
    }

    /// Draws a Smoked Black Glass rounded surface with layered soft shadow and subtle silver-white border sheen.
    pub fn draw_smoked_glass(&self, rect: D2D_RECT_F, radius: f32, opacity: f32, draw_shadow: bool) {
        unsafe {
            if draw_shadow {
                // Fast multi-ring GPU soft drop shadow (zero CPU blur cost)
                for i in (1..=4).rev() {
                    let spread = i as f32 * 2.8;
                    let y_off = i as f32 * 1.4;
                    let alpha = 0.085 * (5 - i) as f32 / 4.0;
                    if let Some(sb) = self.brush(0.0, 0.0, 0.0, alpha) {
                        let rr = D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: rect.left - spread,
                                top: rect.top - spread * 0.4 + y_off,
                                right: rect.right + spread,
                                bottom: rect.bottom + spread + y_off,
                            },
                            radiusX: radius + spread * 0.6,
                            radiusY: radius + spread * 0.6,
                        };
                        self.dc.FillRoundedRectangle(&rr, &sb);
                    }
                }
            }

            let rr = D2D1_ROUNDED_RECT {
                rect,
                radiusX: radius,
                radiusY: radius,
            };

            // Pure neutral smoked black glass (zero blue/green tint; low alpha lets DWM Acrylic shine through)
            if let Some(fill) = self.brush(0.055, 0.058, 0.064, opacity.clamp(0.15, 0.96)) {
                self.dc.FillRoundedRectangle(&rr, &fill);
            }

            // Crisp hairline silver-white glass rim
            if let Some(rim) = self.brush(1.0, 1.0, 1.0, 0.14) {
                let inset = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: rect.left + 0.5,
                        top: rect.top + 0.5,
                        right: rect.right - 0.5,
                        bottom: rect.bottom - 0.5,
                    },
                    radiusX: (radius - 0.5).max(0.0),
                    radiusY: (radius - 0.5).max(0.0),
                };
                self.dc.DrawRoundedRectangle(&inset, &rim, 1.0, None);
            }
        }
    }

    pub fn fill_lg_panel(&self, rect: D2D_RECT_F, radius: f32, opacity: f32) {
        unsafe {
            self.lg_panel_fill
                .SetStartPoint(D2D_POINT_2F { x: rect.left, y: rect.top });
            self.lg_panel_fill
                .SetEndPoint(D2D_POINT_2F { x: rect.left, y: rect.bottom });
            self.lg_panel_fill.SetOpacity(opacity.clamp(0.0, 1.0));
            let rr = D2D1_ROUNDED_RECT {
                rect,
                radiusX: radius,
                radiusY: radius,
            };
            self.dc.FillRoundedRectangle(&rr, &self.lg_panel_fill);
        }
    }

    pub fn fill_lg_capsule(&self, rect: D2D_RECT_F, radius: f32, opacity: f32) {
        unsafe {
            self.lg_capsule_fill
                .SetStartPoint(D2D_POINT_2F { x: rect.left, y: rect.top });
            self.lg_capsule_fill
                .SetEndPoint(D2D_POINT_2F { x: rect.left, y: rect.bottom });
            self.lg_capsule_fill.SetOpacity(opacity.clamp(0.0, 1.0));
            let rr = D2D1_ROUNDED_RECT {
                rect,
                radiusX: radius,
                radiusY: radius,
            };
            self.dc.FillRoundedRectangle(&rr, &self.lg_capsule_fill);
        }
    }

    pub fn stroke_lg_rim(&self, rect: D2D_RECT_F, radius: f32, width: f32, inset: f32, opacity: f32) {
        unsafe {
            self.lg_rim_stroke
                .SetStartPoint(D2D_POINT_2F { x: rect.left, y: rect.top });
            self.lg_rim_stroke
                .SetEndPoint(D2D_POINT_2F { x: rect.right, y: rect.bottom });
            self.lg_rim_stroke.SetOpacity(opacity.clamp(0.0, 1.0));
            let rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: rect.left + inset,
                    top: rect.top + inset,
                    right: rect.right - inset,
                    bottom: rect.bottom - inset,
                },
                radiusX: (radius - inset).max(0.0),
                radiusY: (radius - inset).max(0.0),
            };
            self.dc.DrawRoundedRectangle(&rr, &self.lg_rim_stroke, width, None);
        }
    }

    fn draw_soft_shadow(&self, rect: D2D_RECT_F, radius: f32, base_alpha: f32) {
        unsafe {
            for i in (1..=4).rev() {
                let spread = i as f32 * 2.8;
                let y_off = i as f32 * 1.4;
                let alpha = base_alpha * (5 - i) as f32 / 4.0;
                if let Some(sb) = self.brush(0.0, 0.0, 0.0, alpha) {
                    let rr = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: rect.left - spread,
                            top: rect.top - spread * 0.4 + y_off,
                            right: rect.right + spread,
                            bottom: rect.bottom + spread + y_off,
                        },
                        radiusX: radius + spread * 0.6,
                        radiusY: radius + spread * 0.6,
                    };
                    self.dc.FillRoundedRectangle(&rr, &sb);
                }
            }
        }
    }

    pub fn draw_themed_glass(
        &self,
        cfg: &AppConfig,
        role: SurfaceRole,
        rect: D2D_RECT_F,
        radius: f32,
        opacity: f32,
        draw_shadow: bool,
    ) {
        if !cfg.is_liquid_glass() {
            self.draw_smoked_glass(
                rect,
                radius,
                (opacity * cfg.glass_tint).clamp(0.15, 0.96),
                draw_shadow,
            );
            return;
        }

        match role {
            SurfaceRole::DockCapsule => {
                if draw_shadow {
                    self.draw_soft_shadow(rect, radius, 0.055);
                }
                self.fill_rounded_rect(
                    rect,
                    radius,
                    (0.07, 0.10, 0.16, (0.20 * cfg.glass_tint).clamp(0.12, 0.34)),
                );
                self.fill_lg_capsule(
                    rect,
                    radius,
                    (opacity * 1.15 * cfg.glass_tint).clamp(0.55, 1.0),
                );
                self.stroke_lg_rim(rect, radius, 1.25, 0.6, 1.0);
                let lip_x0 = rect.left + radius * 0.7;
                let lip_x1 = rect.right - radius * 0.7;
                if lip_x1 > lip_x0 {
                    self.draw_line(
                        lip_x0,
                        rect.top + 1.4,
                        lip_x1,
                        rect.top + 1.4,
                        1.0,
                        (1.0, 1.0, 1.0, 0.38),
                    );
                }
            }
            SurfaceRole::IslandPill => {
                if draw_shadow {
                    self.draw_soft_shadow(rect, radius, 0.070);
                }
                self.fill_rounded_rect(
                    rect,
                    radius,
                    (0.06, 0.085, 0.135, (0.42 * cfg.glass_tint).clamp(0.32, 0.62)),
                );
                self.fill_lg_panel(rect, radius, 0.85);
                self.stroke_lg_rim(rect, radius, 1.25, 0.6, 1.0);
            }
            SurfaceRole::ControlCenterTray => {
                if draw_shadow {
                    self.draw_soft_shadow(rect, radius, 0.055);
                }
                let base_a = if cfg.acrylic_backdrop {
                    (0.09 * cfg.glass_tint).clamp(0.05, 0.18)
                } else {
                    0.30
                };
                self.fill_rounded_rect(rect, radius, (0.08, 0.11, 0.17, base_a));
                self.fill_lg_panel(rect, radius, 0.45);
                self.stroke_lg_rim(rect, radius, 1.0, 0.5, 0.50);
            }
            SurfaceRole::DenseOverlay => {
                if draw_shadow {
                    self.draw_soft_shadow(rect, radius, 0.055);
                }
                let base_a = if cfg.acrylic_backdrop {
                    (0.28 * cfg.glass_tint).clamp(0.24, 0.42)
                } else {
                    (0.54 * cfg.glass_tint).clamp(0.42, 0.72)
                };
                self.fill_rounded_rect(rect, radius, (0.07, 0.10, 0.16, base_a));
                self.fill_lg_panel(rect, radius, 0.95);
                self.stroke_lg_rim(rect, radius, 1.25, 0.6, 0.92);
            }
        }
    }

    pub fn draw_themed_card(&self, cfg: &AppConfig, rect: D2D_RECT_F, radius: f32, hovered: bool) {
        if !cfg.is_liquid_glass() {
            self.fill_rounded_rect(
                rect,
                radius,
                (0.045, 0.048, 0.058, if hovered { 0.50 } else { 0.40 }),
            );
            self.stroke_rounded_rect(
                D2D_RECT_F {
                    left: rect.left + 0.5,
                    top: rect.top + 0.5,
                    right: rect.right - 0.5,
                    bottom: rect.bottom - 0.5,
                },
                (radius - 0.5).max(0.0),
                1.0,
                (1.0, 1.0, 1.0, if hovered { 0.18 } else { 0.12 }),
            );
            return;
        }

        // Floating luminous Liquid Glass capsule
        self.fill_rounded_rect(
            D2D_RECT_F {
                left: rect.left + 0.5,
                top: rect.top + 1.5,
                right: rect.right - 0.5,
                bottom: rect.bottom + 1.5,
            },
            radius,
            (0.0, 0.02, 0.06, 0.16),
        );
        self.fill_rounded_rect(
            rect,
            radius,
            (0.06, 0.09, 0.15, if hovered { 0.28 } else { 0.22 }),
        );
        self.fill_lg_capsule(rect, radius, if hovered { 1.0 } else { 0.85 });
        self.stroke_lg_rim(rect, radius, 1.15, 0.55, if hovered { 1.0 } else { 0.84 });
    }

    pub fn fill_rounded_rect(&self, rect: D2D_RECT_F, radius: f32, rgba: (f32, f32, f32, f32)) {
        if let Some(b) = self.brush(rgba.0, rgba.1, rgba.2, rgba.3) {
            unsafe {
                let rr = D2D1_ROUNDED_RECT {
                    rect,
                    radiusX: radius,
                    radiusY: radius,
                };
                self.dc.FillRoundedRectangle(&rr, &b);
            }
        }
    }

    pub fn fill_ellipse(&self, cx: f32, cy: f32, rx: f32, ry: f32, rgba: (f32, f32, f32, f32)) {
        if let Some(b) = self.brush(rgba.0, rgba.1, rgba.2, rgba.3) {
            unsafe {
                let el = D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: rx,
                    radiusY: ry,
                };
                self.dc.FillEllipse(&el, &b);
            }
        }
    }

    pub fn stroke_rounded_rect(
        &self,
        rect: D2D_RECT_F,
        radius: f32,
        width: f32,
        rgba: (f32, f32, f32, f32),
    ) {
        if let Some(b) = self.brush(rgba.0, rgba.1, rgba.2, rgba.3) {
            unsafe {
                let rr = D2D1_ROUNDED_RECT {
                    rect,
                    radiusX: radius,
                    radiusY: radius,
                };
                self.dc.DrawRoundedRectangle(&rr, &b, width, None);
            }
        }
    }

    pub fn draw_text(
        &self,
        text: &str,
        fmt: &IDWriteTextFormat,
        rect: D2D_RECT_F,
        rgba: (f32, f32, f32, f32),
    ) {
        if text.is_empty() {
            return;
        }
        if let Some(b) = self.brush(rgba.0, rgba.1, rgba.2, rgba.3) {
            let wide: Vec<u16> = text.encode_utf16().collect();
            unsafe {
                self.dc.DrawText(
                    &wide,
                    fmt,
                    &rect,
                    &b,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        }
    }

    pub fn draw_text_themed(
        &self,
        cfg: &AppConfig,
        text: &str,
        fmt: &IDWriteTextFormat,
        rect: D2D_RECT_F,
        rgba: (f32, f32, f32, f32),
    ) {
        if text.is_empty() {
            return;
        }
        let wide: Vec<u16> = text.encode_utf16().collect();
        if cfg.is_liquid_glass() {
            if let Some(shadow_b) = self.brush(0.01, 0.03, 0.08, 0.42 * rgba.3) {
                let shadow_rect = D2D_RECT_F {
                    left: rect.left,
                    top: rect.top + 0.85,
                    right: rect.right,
                    bottom: rect.bottom + 0.85,
                };
                unsafe {
                    self.dc.DrawText(
                        &wide,
                        fmt,
                        &shadow_rect,
                        &shadow_b,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
            }
        }
        if let Some(b) = self.brush(rgba.0, rgba.1, rgba.2, rgba.3) {
            unsafe {
                self.dc.DrawText(
                    &wide,
                    fmt,
                    &rect,
                    &b,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        }
    }

    pub fn draw_text_sensitive(
        &self,
        text: &str,
        fmt: &IDWriteTextFormat,
        rect: D2D_RECT_F,
        rgba: (f32, f32, f32, f32),
    ) {
        if text.is_empty() {
            return;
        }
        if let Some(b) = self.brush(rgba.0, rgba.1, rgba.2, rgba.3) {
            let mut wide: Vec<u16> = text.encode_utf16().collect();
            unsafe {
                self.dc.DrawText(
                    &wide,
                    fmt,
                    &rect,
                    &b,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                );
                for w in &mut wide {
                    std::ptr::write_volatile(w, 0);
                }
            }
            std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
        }
    }

    /// Draws text through hardware `D2D1GaussianBlur` using a dedicated offscreen `ID2D1DeviceContext`
    /// so `self.dc` never changes targets mid-frame (100% Direct2D spec compliant).
    pub fn draw_blurred_text(
        &self,
        text: &str,
        fmt: &IDWriteTextFormat,
        rect: D2D_RECT_F,
        rgba: (f32, f32, f32, f32),
        std_dev: f32,
    ) {
        if text.is_empty() {
            return;
        }
        let Some(blur) = &self.blur_effect else {
            self.draw_text("••••••", fmt, rect, rgba);
            return;
        };
        let w = ((rect.right - rect.left).ceil().max(8.0) * self.dpi_scale) as u32;
        let h = ((rect.bottom - rect.top).ceil().max(8.0) * self.dpi_scale) as u32;

        unsafe {
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0 * self.dpi_scale,
                dpiY: 96.0 * self.dpi_scale,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET,
                ..Default::default()
            };
            let Ok(offscreen) = self.blur_dc.CreateBitmap(
                windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U { width: w, height: h },
                None,
                0,
                &props,
            ) else {
                self.draw_text("••••••", fmt, rect, rgba);
                return;
            };

            self.blur_dc.SetTarget(&offscreen);
            self.blur_dc.BeginDraw();
            self.blur_dc.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));
            self.blur_brush.SetColor(&D2D1_COLOR_F {
                r: rgba.0,
                g: rgba.1,
                b: rgba.2,
                a: rgba.3,
            });
            let local_rect = D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: rect.right - rect.left,
                bottom: rect.bottom - rect.top,
            };
            let wide: Vec<u16> = text.encode_utf16().collect();
            self.blur_dc.DrawText(
                &wide,
                fmt,
                &local_rect,
                &self.blur_brush,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
            );
            let _ = self.blur_dc.EndDraw(None, None);
            self.blur_dc.SetTarget(None::<&ID2D1Image>);

            blur.SetInput(0, &offscreen, true);
            let sd = std_dev.clamp(1.0, 10.0);
            let _ = blur.SetValue(
                D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32,
                windows::Win32::Graphics::Direct2D::D2D1_PROPERTY_TYPE_FLOAT,
                &sd.to_ne_bytes(),
            );
            let border_soft: u32 = 0; // D2D1_BORDER_MODE_SOFT
            let _ = blur.SetValue(
                D2D1_GAUSSIANBLUR_PROP_BORDER_MODE.0 as u32,
                windows::Win32::Graphics::Direct2D::D2D1_PROPERTY_TYPE_ENUM,
                &border_soft.to_ne_bytes(),
            );
            if let Ok(output) = blur.GetOutput() {
                self.dc.DrawImage(
                    &output,
                    Some(&D2D_POINT_2F {
                        x: rect.left,
                        y: rect.top,
                    }),
                    None,
                    D2D1_INTERPOLATION_MODE_LINEAR,
                    D2D1_COMPOSITE_MODE_SOURCE_OVER,
                );
            }
        }
    }

    pub fn draw_bitmap(&self, bmp: &ID2D1Bitmap1, dest: D2D_RECT_F, opacity: f32) {
        unsafe {
            self.dc.DrawBitmap(
                bmp,
                Some(&dest),
                opacity,
                D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                None,
                None,
            );
        }
    }

    pub fn push_rounded_clip(&self, rect: D2D_RECT_F, radius: f32) -> bool {
        unsafe {
            let rr = D2D1_ROUNDED_RECT {
                rect,
                radiusX: radius,
                radiusY: radius,
            };
            if let Ok(geom) = self.d2d_factory.CreateRoundedRectangleGeometry(&rr) {
                let clip: ID2D1Geometry = geom.into();
                let params = D2D1_LAYER_PARAMETERS1 {
                    contentBounds: rect,
                    geometricMask: std::mem::ManuallyDrop::new(Some(clip)),
                    maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    maskTransform: windows::Foundation::Numerics::Matrix3x2::identity(),
                    opacity: 1.0,
                    opacityBrush: std::mem::ManuallyDrop::new(None),
                    layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                };
                self.dc.PushLayer(&params, None);
                std::mem::ManuallyDrop::into_inner(params.geometricMask);
                return true;
            }
            false
        }
    }

    pub fn pop_rounded_clip(&self) {
        unsafe {
            self.dc.PopLayer();
        }
    }

    pub fn draw_bitmap_rounded(
        &self,
        bmp: &ID2D1Bitmap1,
        dest: D2D_RECT_F,
        radius: f32,
        opacity: f32,
    ) {
        unsafe {
            let rr = D2D1_ROUNDED_RECT {
                rect: dest,
                radiusX: radius,
                radiusY: radius,
            };
            if let Ok(geom) = self.d2d_factory.CreateRoundedRectangleGeometry(&rr) {
                let clip: ID2D1Geometry = geom.into();
                let params = D2D1_LAYER_PARAMETERS1 {
                    contentBounds: dest,
                    geometricMask: std::mem::ManuallyDrop::new(Some(clip)),
                    maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    maskTransform: windows::Foundation::Numerics::Matrix3x2::identity(),
                    opacity: 1.0,
                    opacityBrush: std::mem::ManuallyDrop::new(None),
                    layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                };
                self.dc.PushLayer(&params, None);
                self.dc.DrawBitmap(
                    bmp,
                    Some(&dest),
                    opacity,
                    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                    None,
                    None,
                );
                self.dc.PopLayer();
                std::mem::ManuallyDrop::into_inner(params.geometricMask);
            } else {
                self.draw_bitmap(bmp, dest, opacity);
            }
        }
    }

    pub fn fill_triangle(
        &self,
        p0: (f32, f32),
        p1: (f32, f32),
        p2: (f32, f32),
        rgba: (f32, f32, f32, f32),
    ) {
        let Some(b) = self.brush(rgba.0, rgba.1, rgba.2, rgba.3) else {
            return;
        };
        unsafe {
            let Ok(path) = self.d2d_factory.CreatePathGeometry() else {
                return;
            };
            let Ok(sink) = path.Open() else {
                return;
            };
            sink.BeginFigure(D2D_POINT_2F { x: p0.0, y: p0.1 }, D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLine(D2D_POINT_2F { x: p1.0, y: p1.1 });
            sink.AddLine(D2D_POINT_2F { x: p2.0, y: p2.1 });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            if sink.Close().is_ok() {
                self.dc.FillGeometry(&path, &b, None);
            }
        }
    }

    /// Draws a crisp seamless speaker cone (single PathGeometry, zero diagonal AA seam) + smooth arc sound waves (or X if muted).
    pub fn draw_speaker_icon(
        &self,
        x: f32,
        mid_y: f32,
        level: f32,
        muted: bool,
        rgba: (f32, f32, f32, f32),
    ) {
        if let Some(b) = self.brush(rgba.0, rgba.1, rgba.2, rgba.3) {
            unsafe {
                if let Ok(path) = self.d2d_factory.CreatePathGeometry() {
                    if let Ok(sink) = path.Open() {
                        // Single closed polygon: rounded-feel base + flared acoustic cone
                        sink.BeginFigure(
                            D2D_POINT_2F { x, y: mid_y - 2.5 },
                            D2D1_FIGURE_BEGIN_FILLED,
                        );
                        sink.AddLine(D2D_POINT_2F { x: x + 3.3, y: mid_y - 2.5 });
                        sink.AddLine(D2D_POINT_2F { x: x + 7.7, y: mid_y - 5.9 });
                        sink.AddLine(D2D_POINT_2F { x: x + 8.3, y: mid_y - 5.5 });
                        sink.AddLine(D2D_POINT_2F { x: x + 8.3, y: mid_y + 5.5 });
                        sink.AddLine(D2D_POINT_2F { x: x + 7.7, y: mid_y + 5.9 });
                        sink.AddLine(D2D_POINT_2F { x: x + 3.3, y: mid_y + 2.5 });
                        sink.AddLine(D2D_POINT_2F { x, y: mid_y + 2.5 });
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        if sink.Close().is_ok() {
                            self.dc.FillGeometry(&path, &b, None);
                        }
                    }
                }
            }
        }

        if muted || level <= 0.005 {
            self.draw_line(x + 10.6, mid_y - 2.8, x + 15.4, mid_y + 2.8, 1.6, rgba);
            self.draw_line(x + 15.4, mid_y - 2.8, x + 10.6, mid_y + 2.8, 1.6, rgba);
        } else {
            // Smooth round-capped sound wave arcs
            self.draw_arc(x + 8.2, mid_y, 3.8, -42.0, 84.0, 1.5, rgba);
            if level > 0.45 {
                self.draw_arc(
                    x + 8.2,
                    mid_y,
                    6.7,
                    -46.0,
                    92.0,
                    1.5,
                    (rgba.0, rgba.1, rgba.2, rgba.3 * 0.80),
                );
            }
        }
    }

    pub fn draw_line(
        &self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        width: f32,
        rgba: (f32, f32, f32, f32),
    ) {
        if let Some(b) = self.brush(rgba.0, rgba.1, rgba.2, rgba.3) {
            unsafe {
                self.dc.DrawLine(
                    D2D_POINT_2F { x: x0, y: y0 },
                    D2D_POINT_2F { x: x1, y: y1 },
                    &b,
                    width,
                    None,
                );
            }
        }
    }

    pub fn stroke_ellipse(
        &self,
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        width: f32,
        rgba: (f32, f32, f32, f32),
    ) {
        if let Some(b) = self.brush(rgba.0, rgba.1, rgba.2, rgba.3) {
            unsafe {
                let ell = D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: rx,
                    radiusY: ry,
                };
                self.dc.DrawEllipse(&ell, &b, width, None);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_arc(
        &self,
        cx: f32,
        cy: f32,
        radius: f32,
        start_deg: f32,
        sweep_deg: f32,
        stroke: f32,
        rgba: (f32, f32, f32, f32),
    ) {
        if radius <= 0.0 || stroke <= 0.0 || sweep_deg.abs() <= 0.001 {
            return;
        }
        if sweep_deg.abs() >= 359.99 {
            self.stroke_ellipse(cx, cy, radius, radius, stroke, rgba);
            return;
        }
        let Some(b) = self.brush(rgba.0, rgba.1, rgba.2, rgba.3) else {
            return;
        };

        let start_rad = start_deg.to_radians();
        let end_rad = (start_deg + sweep_deg).to_radians();
        let start_pt = D2D_POINT_2F {
            x: cx + radius * start_rad.cos(),
            y: cy + radius * start_rad.sin(),
        };
        let end_pt = D2D_POINT_2F {
            x: cx + radius * end_rad.cos(),
            y: cy + radius * end_rad.sin(),
        };

        let arc = D2D1_ARC_SEGMENT {
            point: end_pt,
            size: D2D_SIZE_F {
                width: radius,
                height: radius,
            },
            rotationAngle: 0.0,
            sweepDirection: if sweep_deg >= 0.0 {
                D2D1_SWEEP_DIRECTION_CLOCKWISE
            } else {
                D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE
            },
            arcSize: if sweep_deg.abs() > 180.0 {
                D2D1_ARC_SIZE_LARGE
            } else {
                D2D1_ARC_SIZE_SMALL
            },
        };

        let stroke_props = D2D1_STROKE_STYLE_PROPERTIES1 {
            startCap: D2D1_CAP_STYLE_ROUND,
            endCap: D2D1_CAP_STYLE_ROUND,
            dashCap: D2D1_CAP_STYLE_ROUND,
            lineJoin: D2D1_LINE_JOIN_ROUND,
            miterLimit: 10.0,
            dashStyle: D2D1_DASH_STYLE_SOLID,
            dashOffset: 0.0,
            transformType: D2D1_STROKE_TRANSFORM_TYPE_NORMAL,
        };

        unsafe {
            let Ok(path) = self.d2d_factory.CreatePathGeometry() else {
                return;
            };
            let Ok(sink) = path.Open() else {
                return;
            };
            sink.BeginFigure(start_pt, D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddArc(&arc);
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            if sink.Close().is_ok() {
                let style: Option<ID2D1StrokeStyle> = self
                    .d2d_factory
                    .CreateStrokeStyle(&stroke_props, None)
                    .ok()
                    .and_then(|s| s.cast().ok());
                self.dc.DrawGeometry(&path, &b, stroke, style.as_ref());
            }
        }
    }
}

fn stop(position: f32, r: f32, g: f32, b: f32, a: f32) -> D2D1_GRADIENT_STOP {
    D2D1_GRADIENT_STOP {
        position,
        color: D2D1_COLOR_F { r, g, b, a },
    }
}

fn create_linear_gradient_brush(
    dc: &ID2D1DeviceContext,
    stops: &[D2D1_GRADIENT_STOP],
) -> Result<ID2D1LinearGradientBrush> {
    unsafe {
        let stop_collection = dc.CreateGradientStopCollection(
            stops,
            D2D1_COLOR_SPACE_SRGB,
            D2D1_COLOR_SPACE_SRGB,
            D2D1_BUFFER_PRECISION_8BPC_UNORM,
            D2D1_EXTEND_MODE_CLAMP,
            D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED,
        )?;
        let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: D2D_POINT_2F { x: 0.0, y: 0.0 },
            endPoint: D2D_POINT_2F { x: 0.0, y: 1.0 },
        };
        dc.CreateLinearGradientBrush(&props, None, &stop_collection)
    }
}

#[repr(C)]
struct AccentPolicy {
    accent_state: u32,
    accent_flags: u32,
    gradient_color: u32,
    animation_id: u32,
}

#[repr(C)]
struct WindowCompositionAttribData {
    attrib: u32,
    data: *mut std::ffi::c_void,
    size_of_data: usize,
}

type SetWindowCompositionAttributeFn =
    unsafe extern "system" fn(HWND, *mut WindowCompositionAttribData) -> BOOL;

fn set_window_composition_acrylic(hwnd: HWND, mode: BackdropMode) {
    static SWCA: std::sync::OnceLock<Option<SetWindowCompositionAttributeFn>> =
        std::sync::OnceLock::new();
    let func = *SWCA.get_or_init(|| unsafe {
        let user32 = GetModuleHandleW(w!("user32.dll")).ok()?;
        let proc = GetProcAddress(user32, s!("SetWindowCompositionAttribute"))?;
        Some(std::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            SetWindowCompositionAttributeFn,
        >(proc))
    });
    let Some(swca) = func else {
        return;
    };

    let mut policy = match mode {
        BackdropMode::SmokedAcrylic => AccentPolicy {
            accent_state: 4, // ACCENT_ENABLE_ACRYLICBLURBEHIND
            accent_flags: 2,
            gradient_color: 0x1010_1216,
            animation_id: 0,
        },
        BackdropMode::LiquidGlass => AccentPolicy {
            accent_state: 4, // ACCENT_ENABLE_ACRYLICBLURBEHIND
            accent_flags: 2,
            gradient_color: 0x12FA_F2EC, // 0xAABBGGRR crystal sheer sky-ice tint
            animation_id: 0,
        },
        BackdropMode::None => AccentPolicy {
            accent_state: 0, // ACCENT_DISABLED
            accent_flags: 0,
            gradient_color: 0,
            animation_id: 0,
        },
    };
    let mut data = WindowCompositionAttribData {
        attrib: 19, // WCA_ACCENT_POLICY
        data: (&mut policy as *mut AccentPolicy).cast(),
        size_of_data: std::mem::size_of::<AccentPolicy>(),
    };
    unsafe {
        let _ = swca(hwnd, &mut data);
    }
}

/// Applies or removes Windows 11 Acrylic backdrop on overlay HWNDs.
/// Uses `ACCENT_ENABLE_ACRYLICBLURBEHIND` so blur persists cleanly across focus changes and
/// `SW_HIDE -> SW_SHOW` transitions instead of falling back to Windows 11's solid inactive tint.
/// When `mode == BackdropMode::None`, clears backdrop & corner frame completely so pure
/// DirectComposition per-pixel alpha transparency matches the Dock and Dynamic Island identically.
pub fn apply_dwm_backdrop(hwnd: HWND, mode: BackdropMode) {
    unsafe {
        let backdrop_auto: i32 = 0; // DWMSBT_AUTO (never let SystemBackdrop fall back to flat grey)
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            &backdrop_auto as *const _ as *const _,
            std::mem::size_of::<i32>() as u32,
        );
        if mode != BackdropMode::None {
            let dark: i32 = 1;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark as *const _ as *const _,
                std::mem::size_of::<i32>() as u32,
            );
            let corner = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner as *const _ as *const _,
                std::mem::size_of_val(&corner) as u32,
            );
            let margins = MARGINS {
                cxLeftWidth: -1,
                cxRightWidth: -1,
                cyTopHeight: -1,
                cyBottomHeight: -1,
            };
            let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
            set_window_composition_acrylic(hwnd, mode);
        } else {
            set_window_composition_acrylic(hwnd, BackdropMode::None);
            let corner = DWMWCP_DONOTROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner as *const _ as *const _,
                std::mem::size_of_val(&corner) as u32,
            );
            let margins = MARGINS {
                cxLeftWidth: 0,
                cxRightWidth: 0,
                cyTopHeight: 0,
                cyBottomHeight: 0,
            };
            let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
        }
    }
}

#[allow(dead_code)]
pub fn apply_dwm_acrylic(hwnd: HWND, enabled: bool) {
    apply_dwm_backdrop(
        hwnd,
        if enabled {
            BackdropMode::SmokedAcrylic
        } else {
            BackdropMode::None
        },
    );
}

pub fn rect_f(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}

pub fn point_in_rect(px: f32, py: f32, r: D2D_RECT_F) -> bool {
    px >= r.left && px <= r.right && py >= r.top && py <= r.bottom
}

pub fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
