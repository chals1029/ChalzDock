use windows::core::{s, PCSTR, Result};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D::Fxc::{D3DCompile, D3DCOMPILE_OPTIMIZATION_LEVEL3};
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST;
use windows::Win32::Graphics::Direct3D11::{
    ID3D11BlendState, ID3D11Buffer, ID3D11DepthStencilState, ID3D11Device, ID3D11DeviceContext,
    ID3D11PixelShader, ID3D11RasterizerState, ID3D11RenderTargetView, ID3D11SamplerState,
    ID3D11ShaderResourceView, ID3D11VertexShader, D3D11_BIND_CONSTANT_BUFFER, D3D11_BLEND_DESC,
    D3D11_BLEND_INV_SRC_ALPHA, D3D11_BLEND_ONE, D3D11_BLEND_OP_ADD, D3D11_BUFFER_DESC,
    D3D11_COLOR_WRITE_ENABLE_ALL, D3D11_COMPARISON_NEVER, D3D11_CPU_ACCESS_WRITE,
    D3D11_CULL_NONE, D3D11_DEPTH_STENCIL_DESC, D3D11_FILL_SOLID, D3D11_FILTER_MIN_MAG_MIP_LINEAR,
    D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_WRITE_DISCARD, D3D11_RASTERIZER_DESC,
    D3D11_RENDER_TARGET_BLEND_DESC, D3D11_SAMPLER_DESC, D3D11_TEXTURE_ADDRESS_CLAMP,
    D3D11_USAGE_DYNAMIC, D3D11_VIEWPORT,
};

const LIQUID_GLASS_HLSL: &str = include_str!("shaders/liquid_glass.hlsl");

#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct GlassCBuffer {
    rect_px: [f32; 4],
    surface_and_win: [f32; 4],
    monitor_bounds: [f32; 4],
    shape_and_optics: [f32; 4],
    frost_and_tint: [f32; 4],
    bulge_params: [f32; 4],
    accent_params: [f32; 4],
    mode_params: [f32; 4],
}

#[derive(Debug, Clone, Copy)]
pub struct GlassDrawParams {
    /// Rounded-rect bounds `(left, top, right, bottom)` in render-target physical pixels.
    pub rect_px: [f32; 4],
    /// Render target dimensions `(width, height)` in physical pixels.
    pub rt_size_px: (u32, u32),
    /// Physical screen coordinates corresponding to `(0, 0)` of the render target.
    pub origin_screen_px: (f32, f32),
    /// Physical screen bounds of the sampled backdrop texture.
    pub monitor_bounds: RECT,
    /// Corner radius in physical pixels.
    pub radius_px: f32,
    pub dpi_scale: f32,
    pub refraction: f32,
    pub dispersion: f32,
    pub frost: f32,
    pub tint: f32,
    /// `0.0` DockCapsule, `1.0` IslandPill, `2.0` ControlCenterTray, `3.0` DenseOverlay, `4.0` Card, `5.0` LiquidDroplet
    pub role_id: f32,
    /// For Cards: hover highlight (`0..1`). For LiquidDroplet (`5.0`): sheer-center slider lens (`0..1`).
    pub hovered: f32,
    /// Dock membrane bulge center along primary axis (`px.x` horizontal, `px.y` vertical) in render-target physical pixels.
    pub bulge_x_px: f32,
    /// Dock membrane bulge Gaussian sigma in physical pixels.
    pub bulge_sigma_px: f32,
    /// Dock membrane outward swell amplitude in physical pixels.
    pub bulge_amp_px: f32,
    /// `false` = horizontal Dock (bulges Y along X); `true` = vertical side Dock (bulges X along Y).
    pub bulge_vertical: bool,
    /// Master alpha multiplier (`0.0..=1.0`).
    pub opacity: f32,
    /// Dominant icon/neighbor RGB color bleeding onto the droplet rim.
    pub accent_rgb: [f32; 3],
    /// Accent color bleed strength (`0.0..=1.0`).
    pub accent_strength: f32,
    /// `true` ONLY when Live Refraction is enabled with an active live DXGI desktop capture frame.
    /// `false` renders the default screen-share-safe alpha-translucent HLSL optical glass shell.
    pub use_backdrop_tex: bool,
}

/// Compiled D3D11 single-draw-call optical Liquid Glass pipeline.
pub struct LiquidGlassRenderer {
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    cbuf: ID3D11Buffer,
    sampler: ID3D11SamplerState,
    blend_state: ID3D11BlendState,
    raster_state: ID3D11RasterizerState,
    depth_state: ID3D11DepthStencilState,
}

impl LiquidGlassRenderer {
    pub fn new(device: &ID3D11Device) -> Result<Self> {
        unsafe {
            let vs_blob = compile_shader(LIQUID_GLASS_HLSL, s!("VSMain"), s!("vs_5_0"))?;
            let ps_blob = compile_shader(LIQUID_GLASS_HLSL, s!("PSMain"), s!("ps_5_0"))?;

            let vs_bytes = std::slice::from_raw_parts(
                vs_blob.GetBufferPointer() as *const u8,
                vs_blob.GetBufferSize(),
            );
            let ps_bytes = std::slice::from_raw_parts(
                ps_blob.GetBufferPointer() as *const u8,
                ps_blob.GetBufferSize(),
            );

            let mut vs = None;
            device.CreateVertexShader(vs_bytes, None, Some(&mut vs))?;
            let vs = vs.unwrap();

            let mut ps = None;
            device.CreatePixelShader(ps_bytes, None, Some(&mut ps))?;
            let ps = ps.unwrap();

            let cbuf_desc = D3D11_BUFFER_DESC {
                ByteWidth: std::mem::size_of::<GlassCBuffer>() as u32,
                Usage: D3D11_USAGE_DYNAMIC,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                MiscFlags: 0,
                StructureByteStride: 0,
            };
            let mut cbuf = None;
            device.CreateBuffer(&cbuf_desc, None, Some(&mut cbuf))?;
            let cbuf = cbuf.unwrap();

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
            device.CreateSamplerState(&samp_desc, Some(&mut sampler))?;
            let sampler = sampler.unwrap();

            // Premultiplied source-over blending (preserves D2D soft shadows painted underneath)
            let mut blend_desc = D3D11_BLEND_DESC::default();
            blend_desc.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D11_BLEND_ONE,
                DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE,
                DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            let mut blend_state = None;
            device.CreateBlendState(&blend_desc, Some(&mut blend_state))?;
            let blend_state = blend_state.unwrap();

            let raster_desc = D3D11_RASTERIZER_DESC {
                FillMode: D3D11_FILL_SOLID,
                CullMode: D3D11_CULL_NONE,
                FrontCounterClockwise: false.into(),
                DepthBias: 0,
                DepthBiasClamp: 0.0,
                SlopeScaledDepthBias: 0.0,
                DepthClipEnable: false.into(),
                ScissorEnable: true.into(),
                MultisampleEnable: false.into(),
                AntialiasedLineEnable: false.into(),
            };
            let mut raster_state = None;
            device.CreateRasterizerState(&raster_desc, Some(&mut raster_state))?;
            let raster_state = raster_state.unwrap();

            let depth_desc = D3D11_DEPTH_STENCIL_DESC {
                DepthEnable: false.into(),
                StencilEnable: false.into(),
                ..Default::default()
            };
            let mut depth_state = None;
            device.CreateDepthStencilState(&depth_desc, Some(&mut depth_state))?;
            let depth_state = depth_state.unwrap();

            Ok(Self {
                vs,
                ps,
                cbuf,
                sampler,
                blend_state,
                raster_state,
                depth_state,
            })
        }
    }

    /// Executes a single-draw-call fullscreen-triangle optical glass pass tightly scissored
    /// to `params.rect_px`. Unbinds RTV and SRV afterward so D2D interop stays hazard-free.
    pub fn draw(
        &self,
        ctx: &ID3D11DeviceContext,
        rtv: &ID3D11RenderTargetView,
        backdrop_srv: Option<&ID3D11ShaderResourceView>,
        params: &GlassDrawParams,
    ) {
        let rt_w = params.rt_size_px.0.max(1);
        let rt_h = params.rt_size_px.1.max(1);
        let mon_w = (params.monitor_bounds.right - params.monitor_bounds.left).max(1) as f32;
        let mon_h = (params.monitor_bounds.bottom - params.monitor_bounds.top).max(1) as f32;

        let bulge_pad = params.bulge_amp_px.max(0.0).ceil() as i32 + 2;
        let (pad_x, pad_y) = if params.bulge_vertical {
            (bulge_pad, 2)
        } else {
            (2, bulge_pad)
        };
        let scissor = RECT {
            left: (params.rect_px[0].floor() as i32 - pad_x).clamp(0, rt_w as i32),
            top: (params.rect_px[1].floor() as i32 - pad_y).clamp(0, rt_h as i32),
            right: (params.rect_px[2].ceil() as i32 + pad_x).clamp(0, rt_w as i32),
            bottom: (params.rect_px[3].ceil() as i32 + pad_y).clamp(0, rt_h as i32),
        };
        if scissor.right <= scissor.left || scissor.bottom <= scissor.top {
            return;
        }

        let use_backdrop = params.use_backdrop_tex && backdrop_srv.is_some();
        let cb = GlassCBuffer {
            rect_px: params.rect_px,
            surface_and_win: [
                rt_w as f32,
                rt_h as f32,
                params.origin_screen_px.0,
                params.origin_screen_px.1,
            ],
            monitor_bounds: [
                params.monitor_bounds.left as f32,
                params.monitor_bounds.top as f32,
                mon_w,
                mon_h,
            ],
            shape_and_optics: [
                params.radius_px,
                params.dpi_scale,
                params.refraction,
                params.dispersion,
            ],
            frost_and_tint: [
                params.frost,
                params.tint,
                params.role_id,
                params.hovered,
            ],
            bulge_params: [
                params.bulge_x_px,
                params.bulge_sigma_px.max(1.0),
                params.bulge_amp_px.max(0.0),
                params.opacity.clamp(0.0, 1.0),
            ],
            accent_params: [
                params.accent_rgb[0].clamp(0.0, 1.0),
                params.accent_rgb[1].clamp(0.0, 1.0),
                params.accent_rgb[2].clamp(0.0, 1.0),
                params.accent_strength.clamp(0.0, 1.0),
            ],
            mode_params: [
                if use_backdrop { 1.0 } else { 0.0 },
                if params.bulge_vertical { 1.0 } else { 0.0 },
                0.0,
                0.0,
            ],
        };

        unsafe {
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            if ctx
                .Map(&self.cbuf, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))
                .is_err()
            {
                return;
            }
            std::ptr::copy_nonoverlapping(
                &cb as *const GlassCBuffer as *const u8,
                mapped.pData as *mut u8,
                std::mem::size_of::<GlassCBuffer>(),
            );
            ctx.Unmap(&self.cbuf, 0);

            let vp = D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: rt_w as f32,
                Height: rt_h as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            };

            let rtvs = [Some(rtv.clone())];
            let cbufs = [Some(self.cbuf.clone())];
            let srvs = [if use_backdrop {
                backdrop_srv.cloned()
            } else {
                None
            }];
            let samps = [Some(self.sampler.clone())];

            ctx.OMSetRenderTargets(Some(&rtvs), None);
            ctx.RSSetViewports(Some(&[vp]));
            ctx.RSSetScissorRects(Some(&[scissor]));
            ctx.RSSetState(&self.raster_state);
            ctx.OMSetBlendState(&self.blend_state, None, 0xFFFF_FFFF);
            ctx.OMSetDepthStencilState(&self.depth_state, 0);

            ctx.IASetInputLayout(None);
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&self.vs, None);
            ctx.PSSetShader(&self.ps, None);
            ctx.PSSetConstantBuffers(0, Some(&cbufs));
            ctx.PSSetShaderResources(0, Some(&srvs));
            ctx.PSSetSamplers(0, Some(&samps));

            ctx.Draw(3, 0);

            // Cleanly unbind RTV and SRV so Direct2D / DXGI ResizeBuffers / CopyResource never hit hazards
            ctx.PSSetShaderResources(0, Some(&[None]));
            ctx.OMSetRenderTargets(None, None);
        }
    }
}

unsafe fn compile_shader(
    source: &str,
    entry: PCSTR,
    target: PCSTR,
) -> Result<windows::Win32::Graphics::Direct3D::ID3DBlob> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cbuffer_is_16_byte_aligned_for_hlsl() {
        assert_eq!(std::mem::size_of::<GlassCBuffer>() % 16, 0);
        assert_eq!(std::mem::size_of::<GlassCBuffer>(), 128);
    }

    #[test]
    fn hlsl_liquid_glass_shader_compiles_vs_and_ps() {
        unsafe {
            let vs = compile_shader(LIQUID_GLASS_HLSL, s!("VSMain"), s!("vs_5_0"))
                .expect("VSMain failed to compile");
            let ps = compile_shader(LIQUID_GLASS_HLSL, s!("PSMain"), s!("ps_5_0"))
                .expect("PSMain failed to compile");
            assert!(vs.GetBufferSize() > 0);
            assert!(ps.GetBufferSize() > 0);
        }
    }
}
