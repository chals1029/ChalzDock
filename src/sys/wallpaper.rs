pub use crate::config::WallpaperFit;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::Write;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use windows::core::{w, Interface, PCWSTR, PROPVARIANT};
use windows::Win32::Foundation::{ERROR_SUCCESS, HWND, RPC_E_CHANGED_MODE};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmapFrameDecode,
    IWICBitmapSource, IWICImagingFactory, WICBitmapCacheOnLoad, WICBitmapDitherTypeNone,
    WICBitmapPaletteTypeCustom, WICBitmapTransformFlipHorizontal, WICBitmapTransformFlipVertical,
    WICBitmapTransformOptions, WICBitmapTransformRotate0, WICBitmapTransformRotate180,
    WICBitmapTransformRotate270, WICBitmapTransformRotate90, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::Storage::FileSystem::{
    MoveFileExW, ReplaceFileW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
};
use windows::Win32::System::Com::StructuredStorage::PropVariantToUInt16;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE,
    REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    DesktopWallpaper, FileOpenDialog, IDesktopWallpaper, IFileOpenDialog, SHCreateMemStream,
    ShellExecuteW, DESKTOP_WALLPAPER_POSITION, DWPOS_CENTER, DWPOS_FILL, DWPOS_FIT,
    FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_GETDESKWALLPAPER,
    SPI_SETDESKWALLPAPER, SW_SHOWNORMAL, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};

pub const CHALZWALL_DOWNLOAD_URL: &str = "https://chalzwall.vercel.app";
const MAX_WALLPAPER_DIM: u32 = 16_384;
const MAX_WALLPAPER_BYTES: usize = 256 * 1024 * 1024;
const MAX_SOURCE_FILE_BYTES: u64 = 128 * 1024 * 1024;
const SUPPORTED_EXTENSIONS: [&str; 5] = ["png", "jpg", "jpeg", "webp", "bmp"];
const DESKTOP_REG_SUBKEY: PCWSTR = w!("Control Panel\\Desktop");

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);
static WALLPAPER_APPLY_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChalzWallLaunch {
    Launched,
    OpenedDownload,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WallpaperFitApplyStatus {
    Applied,
    SkippedStale,
}

struct ComStaGuard {
    should_uninit: bool,
}

impl ComStaGuard {
    fn enter() -> Result<Self, String> {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if hr.is_ok() {
            Ok(Self {
                should_uninit: true,
            })
        } else if hr == RPC_E_CHANGED_MODE {
            Ok(Self {
                should_uninit: false,
            })
        } else {
            Err(format!("COM initialization failed: {hr:?}"))
        }
    }
}

impl Drop for ComStaGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe { CoUninitialize() };
        }
    }
}

struct RegKeyGuard(HKEY);

impl Drop for RegKeyGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }
}

fn wide_os(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain([0]).collect()
}

fn wide_str(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub fn wallpaper_bmp_path() -> PathBuf {
    crate::config::config_dir().join("wallpaper.bmp")
}

/// Maps `WallpaperFit` to the Windows `IDesktopWallpaper` position constant.
pub fn wallpaper_fit_to_desktop_position(fit: WallpaperFit) -> DESKTOP_WALLPAPER_POSITION {
    match fit {
        WallpaperFit::Fill => DWPOS_FILL,
        WallpaperFit::Fit => DWPOS_FIT,
        WallpaperFit::Center => DWPOS_CENTER,
    }
}

/// Maps EXIF Orientation tag (`1..=8`) to WIC `IWICBitmapFlipRotator` transform flags.
/// WIC applies flip before clockwise rotation, so Transpose (5) is `Rotate270 | FlipHorizontal`
/// and Transverse (7) is `Rotate90 | FlipHorizontal` (verified by pixel-coordinate tests).
pub fn exif_orientation_to_wic_transform(orientation: u16) -> WICBitmapTransformOptions {
    match orientation {
        2 => WICBitmapTransformFlipHorizontal,
        3 => WICBitmapTransformRotate180,
        4 => WICBitmapTransformFlipVertical,
        5 => WICBitmapTransformOptions(
            WICBitmapTransformRotate270.0 | WICBitmapTransformFlipHorizontal.0,
        ),
        6 => WICBitmapTransformRotate90,
        7 => WICBitmapTransformOptions(
            WICBitmapTransformRotate90.0 | WICBitmapTransformFlipHorizontal.0,
        ),
        8 => WICBitmapTransformRotate270,
        _ => WICBitmapTransformRotate0,
    }
}

/// Validates that `path` points to an existing file with an allowed image extension.
pub fn validate_wallpaper_source(path: &Path) -> Result<(), String> {
    let meta = fs::metadata(path).map_err(|_| "Wallpaper file does not exist".to_string())?;
    if !meta.is_file() {
        return Err("Wallpaper path is not a regular file".to_string());
    }
    if meta.len() == 0 || meta.len() > MAX_SOURCE_FILE_BYTES {
        return Err("Wallpaper file size is out of supported bounds".to_string());
    }
    let ext = path
        .extension()
        .and_then(OsStr::to_str)
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if !SUPPORTED_EXTENSIONS.iter().any(|allowed| *allowed == ext) {
        return Err(format!("Unsupported wallpaper extension: .{ext}"));
    }
    Ok(())
}

/// Validates decoded image dimensions against `1..=16384` and the `256 MiB` RGB buffer cap.
pub fn validate_wallpaper_dimensions(width: u32, height: u32) -> Result<usize, String> {
    if !(1..=MAX_WALLPAPER_DIM).contains(&width) || !(1..=MAX_WALLPAPER_DIM).contains(&height) {
        return Err(format!(
            "Wallpaper dimensions {width}x{height} out of allowed 1..={MAX_WALLPAPER_DIM} range"
        ));
    }
    let raw_bytes = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(3))
        .ok_or_else(|| "Wallpaper byte size overflow".to_string())?;
    if raw_bytes > MAX_WALLPAPER_BYTES {
        return Err(format!(
            "Wallpaper decoded size ({raw_bytes} bytes) exceeds {MAX_WALLPAPER_BYTES}-byte limit"
        ));
    }
    Ok(raw_bytes)
}

/// Validates dimensions and computes the checked 32-bpp PBGRA buffer byte length (`4 * w * h`).
fn validate_wallpaper_pbgra_size(width: u32, height: u32) -> Result<(u32, usize), String> {
    let _ = validate_wallpaper_dimensions(width, height)?;
    let stride = width
        .checked_mul(4)
        .ok_or_else(|| "Wallpaper PBGRA stride overflow".to_string())?;
    let total = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| "Wallpaper PBGRA byte size overflow".to_string())?;
    Ok((stride, total))
}

/// Composites premultiplied 32-bpp BGRA (`GUID_WICPixelFormat32bppPBGRA`) over an opaque
/// `[B, G, R]` background color, returning tightly packed 24-bpp BGR bytes.
pub fn composite_pbgra_over_bgr(pbgra: &[u8], bg_bgr: [u8; 3]) -> Result<Vec<u8>, String> {
    let (pixels, rem) = pbgra.as_chunks::<4>();
    if !rem.is_empty() {
        return Err("PBGRA buffer length must be a multiple of 4".to_string());
    }
    let mut bgr = Vec::with_capacity(pixels.len().saturating_mul(3));
    for &[b, g, r, a] in pixels {
        let a_u16 = u16::from(a);
        let inv_a = 255 - a_u16;
        let out_b = (u16::from(b).min(a_u16) + (u16::from(bg_bgr[0]) * inv_a + 127) / 255).min(255)
            as u8;
        let out_g = (u16::from(g).min(a_u16) + (u16::from(bg_bgr[1]) * inv_a + 127) / 255).min(255)
            as u8;
        let out_r = (u16::from(r).min(a_u16) + (u16::from(bg_bgr[2]) * inv_a + 127) / 255).min(255)
            as u8;
        bgr.push(out_b);
        bgr.push(out_g);
        bgr.push(out_r);
    }
    Ok(bgr)
}

/// Encodes top-down tightly packed 24-bpp BGR pixel data into a lossless Windows 24-bpp BMP
/// (14-byte BITMAPFILEHEADER + 40-byte BITMAPINFOHEADER + 4-byte padded bottom-up scanlines).
pub fn encode_bmp_24bpp(width: u32, height: u32, bgr_top_down: &[u8]) -> Result<Vec<u8>, String> {
    let expected_raw = validate_wallpaper_dimensions(width, height)?;
    if bgr_top_down.len() != expected_raw {
        return Err(format!(
            "BGR pixel buffer length mismatch: expected {expected_raw}, got {}",
            bgr_top_down.len()
        ));
    }

    let row_bytes = (width as usize) * 3;
    let stride = (row_bytes + 3) & !3;
    let pad = stride - row_bytes;
    let pixel_data_size = stride
        .checked_mul(height as usize)
        .ok_or_else(|| "BMP scanline size overflow".to_string())?;
    let file_size = 54usize
        .checked_add(pixel_data_size)
        .ok_or_else(|| "BMP file size overflow".to_string())?;
    let file_size_u32 = u32::try_from(file_size).map_err(|_| "BMP file exceeds 4 GiB".to_string())?;
    let pixel_size_u32 =
        u32::try_from(pixel_data_size).map_err(|_| "BMP image exceeds 4 GiB".to_string())?;
    let width_i32 = i32::try_from(width).map_err(|_| "BMP width overflow".to_string())?;
    let height_i32 = i32::try_from(height).map_err(|_| "BMP height overflow".to_string())?;

    let mut out = Vec::with_capacity(file_size);

    // 14-byte BITMAPFILEHEADER
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&file_size_u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // bfReserved1
    out.extend_from_slice(&0u16.to_le_bytes()); // bfReserved2
    out.extend_from_slice(&54u32.to_le_bytes()); // bfOffBits

    // 40-byte BITMAPINFOHEADER (positive height => standard bottom-up DIB for maximum shell compatibility)
    out.extend_from_slice(&40u32.to_le_bytes()); // biSize
    out.extend_from_slice(&width_i32.to_le_bytes()); // biWidth
    out.extend_from_slice(&height_i32.to_le_bytes()); // biHeight
    out.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
    out.extend_from_slice(&24u16.to_le_bytes()); // biBitCount
    out.extend_from_slice(&0u32.to_le_bytes()); // biCompression = BI_RGB
    out.extend_from_slice(&pixel_size_u32.to_le_bytes()); // biSizeImage
    out.extend_from_slice(&0i32.to_le_bytes()); // biXPelsPerMeter
    out.extend_from_slice(&0i32.to_le_bytes()); // biYPelsPerMeter
    out.extend_from_slice(&0u32.to_le_bytes()); // biClrUsed
    out.extend_from_slice(&0u32.to_le_bytes()); // biClrImportant

    let padding = [0u8; 3];
    for y in (0..height as usize).rev() {
        let start = y * row_bytes;
        out.extend_from_slice(&bgr_top_down[start..start + row_bytes]);
        if pad > 0 {
            out.extend_from_slice(&padding[..pad]);
        }
    }

    Ok(out)
}

fn atomic_write_with<F>(dest: &Path, write_fn: F) -> Result<(), String>
where
    F: FnOnce(&mut File) -> std::io::Result<()>,
{
    if dest.is_dir() {
        return Err("Destination wallpaper path is a directory".to_string());
    }
    let parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| "Destination wallpaper path has no parent directory".to_string())?;
    fs::create_dir_all(parent).map_err(|e| format!("Create wallpaper directory: {e}"))?;

    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let file_name = dest
        .file_name()
        .and_then(OsStr::to_str)
        .unwrap_or("wallpaper.bmp");
    let tmp = parent.join(format!("{file_name}.{}.{seq}.tmp", std::process::id()));

    let write_res = (|| -> std::io::Result<()> {
        let mut file = File::create(&tmp)?;
        write_fn(&mut file)?;
        file.flush()?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(format!("Write temporary wallpaper BMP: {err}"));
    }

    let replace_res = if dest.exists() {
        let dest_w = wide_os(dest.as_os_str());
        let tmp_w = wide_os(tmp.as_os_str());
        unsafe {
            ReplaceFileW(
                PCWSTR(dest_w.as_ptr()),
                PCWSTR(tmp_w.as_ptr()),
                PCWSTR::null(),
                Default::default(),
                None,
                None,
            )
        }
        .or_else(|_| unsafe {
            MoveFileExW(
                PCWSTR(tmp_w.as_ptr()),
                PCWSTR(dest_w.as_ptr()),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        })
    } else {
        let dest_w = wide_os(dest.as_os_str());
        let tmp_w = wide_os(tmp.as_os_str());
        unsafe {
            MoveFileExW(
                PCWSTR(tmp_w.as_ptr()),
                PCWSTR(dest_w.as_ptr()),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        }
    };

    if let Err(err) = replace_res {
        if fs::rename(&tmp, dest).is_err() {
            let _ = fs::remove_file(&tmp);
            return Err(format!("Replace wallpaper BMP atomically: {err}"));
        }
    }
    Ok(())
}

pub fn write_bmp_atomically(dest: &Path, bmp_bytes: &[u8]) -> Result<(), String> {
    atomic_write_with(dest, |file| file.write_all(bmp_bytes))
}

fn read_exif_orientation(frame: &IWICBitmapFrameDecode) -> u16 {
    let Ok(reader) = (unsafe { frame.GetMetadataQueryReader() }) else {
        return 1;
    };
    for query in [w!("/app1/ifd/{ushort=274}"), w!("/ifd/{ushort=274}")] {
        let mut pv = PROPVARIANT::default();
        if unsafe { reader.GetMetadataByName(query, &mut pv) }.is_ok() {
            if let Ok(val) = unsafe { PropVariantToUInt16(&pv) } {
                if (1..=8).contains(&val) {
                    return val;
                }
            }
        }
    }
    1
}

fn decode_image_to_bgr24(source: &Path) -> Result<(u32, u32, Vec<u8>), String> {
    validate_wallpaper_source(source)?;
    let raw_file = fs::read(source).map_err(|e| format!("Read source wallpaper: {e}"))?;
    let _com = ComStaGuard::enter()?;

    unsafe {
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("Create WIC factory: {e}"))?;
        let stream = SHCreateMemStream(Some(&raw_file))
            .ok_or_else(|| "Create WIC memory stream failed".to_string())?;
        let decoder = wic
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .map_err(|e| format!("Decode wallpaper image: {e}"))?;
        let frame = decoder
            .GetFrame(0)
            .map_err(|e| format!("Read wallpaper frame: {e}"))?;

        // Guard raw dimensions before running flip/rotator or allocating pixel buffers.
        let (mut raw_w, mut raw_h) = (0u32, 0u32);
        frame
            .GetSize(&mut raw_w, &mut raw_h)
            .map_err(|e| format!("Query wallpaper size: {e}"))?;
        let _ = validate_wallpaper_pbgra_size(raw_w, raw_h)?;

        // Apply EXIF orientation if present so portrait/mirrored camera images stay upright.
        // Buffer the frame in memory before rotating so WIC does not re-decode JPEG scanlines
        // per rotated row (avoids >60s stalls on multi-megapixel camera JPEGs).
        let orientation = read_exif_orientation(&frame);
        let oriented_source: IWICBitmapSource = if orientation != 1 {
            let cached = wic
                .CreateBitmapFromSource(&frame, WICBitmapCacheOnLoad)
                .map_err(|e| format!("Cache wallpaper frame before rotation: {e}"))?;
            let rotator = wic
                .CreateBitmapFlipRotator()
                .map_err(|e| format!("Create WIC flip-rotator: {e}"))?;
            rotator
                .Initialize(&cached, exif_orientation_to_wic_transform(orientation))
                .map_err(|e| format!("Apply EXIF orientation {orientation}: {e}"))?;
            rotator
                .cast()
                .map_err(|e| format!("Cast WIC flip-rotator source: {e}"))?
        } else {
            frame
                .cast()
                .map_err(|e| format!("Cast WIC frame source: {e}"))?
        };

        // Read & validate dimensions AFTER orientation transform.
        let (mut w, mut h) = (0u32, 0u32);
        oriented_source
            .GetSize(&mut w, &mut h)
            .map_err(|e| format!("Query oriented wallpaper size: {e}"))?;
        let (pbgra_stride, pbgra_len) = validate_wallpaper_pbgra_size(w, h)?;

        // Convert to premultiplied 32bpp PBGRA so transparent pixels composite cleanly over black.
        let converter = wic
            .CreateFormatConverter()
            .map_err(|e| format!("Create WIC converter: {e}"))?;
        converter
            .Initialize(
                &oriented_source,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .map_err(|e| format!("Convert wallpaper to 32bpp PBGRA: {e}"))?;

        let mut pbgra = vec![0u8; pbgra_len];
        converter
            .CopyPixels(std::ptr::null(), pbgra_stride, &mut pbgra)
            .map_err(|e| format!("Copy wallpaper pixels: {e}"))?;
        let bgr = composite_pbgra_over_bgr(&pbgra, [0, 0, 0])?;
        Ok((w, h, bgr))
    }
}

/// Decodes `source` via WIC (honoring EXIF orientation & alpha compositing) and atomically writes
/// a lossless 24-bpp Windows BMP to `dest`.
pub fn transcode_image_to_lossless_bmp(source: &Path, dest: &Path) -> Result<(), String> {
    let (w, h, bgr) = decode_image_to_bgr24(source)?;
    let bmp = encode_bmp_24bpp(w, h, &bgr)?;
    write_bmp_atomically(dest, &bmp)
}

fn write_wallpaper_fit_registry(fit: WallpaperFit) -> Result<(), String> {
    let (style, tile) = fit.registry_values();
    let mut hkey = HKEY::default();
    let open_status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            DESKTOP_REG_SUBKEY,
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut hkey,
            None,
        )
    };
    if open_status != ERROR_SUCCESS {
        return Err(format!("Open Desktop registry key failed: {open_status:?}"));
    }
    let _guard = RegKeyGuard(hkey);

    for (name, val) in [(w!("WallpaperStyle"), style), (w!("TileWallpaper"), tile)] {
        let bytes: Vec<u8> = val
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        let status = unsafe { RegSetValueExW(hkey, name, 0, REG_SZ, Some(&bytes)) };
        if status != ERROR_SUCCESS {
            return Err(format!("Write Desktop wallpaper style failed: {status:?}"));
        }
    }
    Ok(())
}

fn read_current_desktop_wallpaper() -> Option<PathBuf> {
    let mut buf = vec![0u16; 1024];
    unsafe {
        SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            buf.len() as u32,
            Some(buf.as_mut_ptr() as *mut std::ffi::c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .ok()?;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let path_str = String::from_utf16(&buf[..len]).ok()?;
    let trimmed = path_str.trim();
    if trimmed.is_empty() {
        return None;
    }
    let path = PathBuf::from(trimmed);
    path.is_file().then_some(path)
}

fn set_desktop_wallpaper_path(path: &Path) -> Result<(), String> {
    let wide = wide_os(path.as_os_str());
    unsafe {
        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            Some(wide.as_ptr() as *mut std::ffi::c_void),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
    }
    .map_err(|e| format!("Apply desktop wallpaper via SystemParametersInfoW: {e}"))
}

fn apply_fit_via_desktop_wallpaper(fit: WallpaperFit) -> Result<(), String> {
    let _com = ComStaGuard::enter()?;
    unsafe {
        let desktop: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)
            .map_err(|e| format!("Create IDesktopWallpaper: {e}"))?;
        desktop
            .SetPosition(wallpaper_fit_to_desktop_position(fit))
            .map_err(|e| format!("IDesktopWallpaper::SetPosition failed: {e}"))
    }
}

fn apply_fit_fallback_with<R, S>(
    fit: WallpaperFit,
    current_wallpaper: Option<PathBuf>,
    write_reg: R,
    set_spi: S,
) -> Result<(), String>
where
    R: FnOnce(WallpaperFit) -> Result<(), String>,
    S: FnOnce(&Path) -> Result<(), String>,
{
    write_reg(fit)?;
    // Only re-apply via SPI when Windows already reports an active wallpaper file.
    // Never fall back to wallpaper.bmp so solid-color / slideshow / multi-monitor desktops stay intact.
    if let Some(path) = current_wallpaper.filter(|p| p.is_file()) {
        set_spi(&path)?;
    }
    Ok(())
}

fn apply_wallpaper_fit_unlocked(fit: WallpaperFit) -> Result<(), String> {
    if apply_fit_via_desktop_wallpaper(fit).is_ok() {
        return Ok(());
    }
    let current = read_current_desktop_wallpaper();
    apply_fit_fallback_with(
        fit,
        current,
        write_wallpaper_fit_registry,
        set_desktop_wallpaper_path,
    )
}

fn apply_wallpaper_fit_guarded_with<F>(
    fit: WallpaperFit,
    gen_id: u64,
    latest_gen: &AtomicU64,
    apply_fn: F,
) -> Result<WallpaperFitApplyStatus, String>
where
    F: FnOnce(WallpaperFit) -> Result<(), String>,
{
    let _lock = WALLPAPER_APPLY_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if gen_id != latest_gen.load(Ordering::Acquire) {
        return Ok(WallpaperFitApplyStatus::SkippedStale);
    }
    apply_fn(fit)?;
    Ok(WallpaperFitApplyStatus::Applied)
}

/// Transcodes `source` to `%LOCALAPPDATA%\ChalzDock\wallpaper.bmp`, updates Registry fit values,
/// and applies it immediately via `SystemParametersInfoW(SPI_SETDESKWALLPAPER)`.
pub fn apply_static_wallpaper(source: &Path, fit: WallpaperFit) -> Result<PathBuf, String> {
    let _lock = WALLPAPER_APPLY_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let dest = wallpaper_bmp_path();
    transcode_image_to_lossless_bmp(source, &dest)?;
    write_wallpaper_fit_registry(fit)?;
    set_desktop_wallpaper_path(&dest)?;
    Ok(dest)
}

/// Applies `fit` if `gen_id` is still the latest requested generation inside `WALLPAPER_APPLY_LOCK`.
/// Stale requests return `Ok(WallpaperFitApplyStatus::SkippedStale)` without touching Windows state.
pub fn apply_wallpaper_fit_latest(
    fit: WallpaperFit,
    gen_id: u64,
    latest_gen: &AtomicU64,
) -> Result<WallpaperFitApplyStatus, String> {
    apply_wallpaper_fit_guarded_with(fit, gen_id, latest_gen, apply_wallpaper_fit_unlocked)
}

/// Opens a native Win32 image file picker (`IFileOpenDialog`). Must be invoked on a worker thread.
pub fn browse_for_wallpaper_image(owner: HWND) -> Option<PathBuf> {
    let _com = ComStaGuard::enter().ok()?;
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dialog.GetOptions().unwrap_or_default();
        let _ = dialog.SetOptions(opts | FOS_FILEMUSTEXIST | FOS_PATHMUSTEXIST | FOS_FORCEFILESYSTEM);
        let filters = [COMDLG_FILTERSPEC {
            pszName: w!("Images (*.png;*.jpg;*.jpeg;*.webp;*.bmp)"),
            pszSpec: w!("*.png;*.jpg;*.jpeg;*.webp;*.bmp"),
        }];
        let _ = dialog.SetFileTypes(&filters);
        let _ = dialog.SetTitle(w!("Choose Wallpaper Image"));
        dialog.Show(owner).ok()?;
        let item = dialog.GetResult().ok()?;
        let raw = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path_str = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0 as *const std::ffi::c_void));
        let path_str = path_str?;
        let trimmed = path_str.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(PathBuf::from(trimmed))
        }
    }
}

/// Filters `PATH` entries to absolute directories only so relative/empty entries never resolve CWD.
pub fn collect_absolute_path_dirs(path_env: &OsStr) -> Vec<PathBuf> {
    std::env::split_paths(path_env)
        .filter(|dir| dir.is_absolute())
        .collect()
}

/// Pure helper scanning candidate directories for `ChalzWall.exe` (regular file only).
pub fn find_chalzwall_in_dirs(dirs: &[PathBuf]) -> Option<PathBuf> {
    for dir in dirs {
        let candidate = dir.join("ChalzWall.exe");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Searches standard install locations and absolute `PATH` entries for `ChalzWall.exe`.
pub fn find_chalzwall_executable() -> Option<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            dirs.push(parent.to_path_buf());
        }
    }
    if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
        let base = PathBuf::from(local_app_data);
        dirs.push(base.join("ChalzWall"));
        dirs.push(base.join("Programs").join("ChalzWall"));
    }
    if let Some(program_files) = std::env::var_os("ProgramFiles") {
        dirs.push(PathBuf::from(program_files).join("ChalzWall"));
    }
    if let Some(path_env) = std::env::var_os("PATH") {
        dirs.extend(collect_absolute_path_dirs(&path_env));
    }
    find_chalzwall_in_dirs(&dirs)
}

/// Launches `ChalzWall.exe` if installed (its single-instance mutex opens the Library window
/// if already running), otherwise opens the official download page in the default browser.
pub fn open_chalzwall_or_download() -> Result<ChalzWallLaunch, String> {
    if let Some(exe) = find_chalzwall_executable() {
        Command::new(&exe)
            .spawn()
            .map_err(|e| format!("Spawn ChalzWall: {e}"))?;
        return Ok(ChalzWallLaunch::Launched);
    }
    let url_w = wide_str(CHALZWALL_DOWNLOAD_URL);
    let result = unsafe {
        ShellExecuteW(
            HWND::default(),
            w!("open"),
            PCWSTR(url_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if (result.0 as isize) > 32 {
        Ok(ChalzWallLaunch::OpenedDownload)
    } else {
        Err(format!(
            "Open ChalzWall download URL failed (code {})",
            result.0 as isize
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;
    use std::sync::{mpsc, Arc};
    use windows::Win32::Foundation::GENERIC_WRITE;
    use windows::Win32::Graphics::Imaging::{
        GUID_ContainerFormatJpeg, GUID_ContainerFormatPng, GUID_WICPixelFormat24bppBGR,
        GUID_WICPixelFormat32bppBGRA, WICBitmapEncoderNoCache,
    };

    fn temp_test_dir(tag: &str) -> PathBuf {
        static TEST_SEQ: AtomicU64 = AtomicU64::new(0);
        let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "chalzdock_wallpaper_{tag}_{}_{seq}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn read_bmp_pixel_bgr(bmp: &[u8], x: u32, y: u32) -> (u8, u8, u8) {
        let w = i32::from_le_bytes(bmp[18..22].try_into().unwrap()) as usize;
        let h = i32::from_le_bytes(bmp[22..26].try_into().unwrap()) as usize;
        let stride = (w * 3 + 3) & !3;
        // Bottom-up DIB: visual row `y` is stored at row `h - 1 - y`.
        let offset = 54 + (h - 1 - y as usize) * stride + (x as usize) * 3;
        (bmp[offset], bmp[offset + 1], bmp[offset + 2])
    }

    fn write_wic_exif_jpeg(path: &Path, width: u32, height: u32, bgr: &[u8], orientation: u16) {
        let _com = ComStaGuard::enter().unwrap();
        unsafe {
            let wic: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).unwrap();
            let stream = wic.CreateStream().unwrap();
            let path_w = wide_os(path.as_os_str());
            stream
                .InitializeFromFilename(PCWSTR(path_w.as_ptr()), GENERIC_WRITE.0)
                .unwrap();

            let encoder = wic
                .CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null())
                .unwrap();
            encoder
                .Initialize(&stream, WICBitmapEncoderNoCache)
                .unwrap();

            let mut frame = None;
            encoder
                .CreateNewFrame(&mut frame, std::ptr::null_mut())
                .unwrap();
            let frame = frame.unwrap();
            frame.Initialize(None).unwrap();
            frame.SetSize(width, height).unwrap();
            let mut fmt = GUID_WICPixelFormat24bppBGR;
            frame.SetPixelFormat(&mut fmt).unwrap();

            let writer = frame.GetMetadataQueryWriter().unwrap();
            let pv = PROPVARIANT::from(orientation);
            writer
                .SetMetadataByName(w!("/app1/ifd/{ushort=274}"), &pv)
                .unwrap();

            frame.WritePixels(height, width * 3, bgr).unwrap();
            frame.Commit().unwrap();
            encoder.Commit().unwrap();
        }
    }

    fn write_wic_bgra_png(path: &Path, width: u32, height: u32, bgra: &[u8]) {
        let _com = ComStaGuard::enter().unwrap();
        unsafe {
            let wic: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).unwrap();
            let stream = wic.CreateStream().unwrap();
            let path_w = wide_os(path.as_os_str());
            stream
                .InitializeFromFilename(PCWSTR(path_w.as_ptr()), GENERIC_WRITE.0)
                .unwrap();

            let encoder = wic
                .CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())
                .unwrap();
            encoder
                .Initialize(&stream, WICBitmapEncoderNoCache)
                .unwrap();

            let mut frame = None;
            encoder
                .CreateNewFrame(&mut frame, std::ptr::null_mut())
                .unwrap();
            let frame = frame.unwrap();
            frame.Initialize(None).unwrap();
            frame.SetSize(width, height).unwrap();
            let mut fmt = GUID_WICPixelFormat32bppBGRA;
            frame.SetPixelFormat(&mut fmt).unwrap();

            frame.WritePixels(height, width * 4, bgra).unwrap();
            frame.Commit().unwrap();
            encoder.Commit().unwrap();
        }
    }

    #[test]
    fn wallpaper_fit_registry_values_and_config_round_trip() {
        assert_eq!(WallpaperFit::Fill.registry_values(), ("10", "0"));
        assert_eq!(WallpaperFit::Fit.registry_values(), ("6", "0"));
        assert_eq!(WallpaperFit::Center.registry_values(), ("0", "0"));
        assert_eq!(wallpaper_fit_to_desktop_position(WallpaperFit::Fill), DWPOS_FILL);
        assert_eq!(wallpaper_fit_to_desktop_position(WallpaperFit::Fit), DWPOS_FIT);
        assert_eq!(
            wallpaper_fit_to_desktop_position(WallpaperFit::Center),
            DWPOS_CENTER
        );

        let legacy: AppConfig = serde_json::from_str(r#"{"dock_height":52}"#).unwrap();
        assert_eq!(legacy.wallpaper_fit, WallpaperFit::Fill);
        assert_eq!(AppConfig::default().wallpaper_fit, WallpaperFit::Fill);

        for (fit, expected) in [
            (WallpaperFit::Fill, "fill"),
            (WallpaperFit::Fit, "fit"),
            (WallpaperFit::Center, "center"),
        ] {
            assert!(!fit.label().is_empty());
            let cfg = AppConfig {
                wallpaper_fit: fit,
                ..AppConfig::default()
            };
            let json = serde_json::to_value(&cfg).unwrap();
            assert_eq!(json["wallpaper_fit"], expected);
            let restored: AppConfig = serde_json::from_value(json).unwrap();
            assert_eq!(restored.wallpaper_fit, fit);
        }
    }

    #[test]
    fn encode_bmp_24bpp_handles_odd_width_stride_padding_and_valid_headers() {
        // 3x2 image => 9 bytes per row, padded to 12 bytes (3 zero padding bytes per row).
        let bgr_top_down: Vec<u8> = vec![
            // Top row (y = 0)
            10, 20, 30, 40, 50, 60, 70, 80, 90,
            // Bottom row (y = 1)
            1, 2, 3, 4, 5, 6, 7, 8, 9,
        ];
        let bmp = encode_bmp_24bpp(3, 2, &bgr_top_down).unwrap();
        let expected_pixel_bytes = 12 * 2;
        let expected_file_size = 54 + expected_pixel_bytes;

        assert_eq!(bmp.len(), expected_file_size);
        assert_eq!(&bmp[0..2], b"BM");
        assert_eq!(
            u32::from_le_bytes(bmp[2..6].try_into().unwrap()),
            expected_file_size as u32
        );
        assert_eq!(u32::from_le_bytes(bmp[10..14].try_into().unwrap()), 54);
        assert_eq!(u32::from_le_bytes(bmp[14..18].try_into().unwrap()), 40);
        assert_eq!(i32::from_le_bytes(bmp[18..22].try_into().unwrap()), 3);
        assert_eq!(i32::from_le_bytes(bmp[22..26].try_into().unwrap()), 2);
        assert_eq!(u16::from_le_bytes(bmp[26..28].try_into().unwrap()), 1);
        assert_eq!(u16::from_le_bytes(bmp[28..30].try_into().unwrap()), 24);
        assert_eq!(u32::from_le_bytes(bmp[30..34].try_into().unwrap()), 0);
        assert_eq!(
            u32::from_le_bytes(bmp[34..38].try_into().unwrap()),
            expected_pixel_bytes as u32
        );

        // Bottom-up DIB: first scanline in file is y = 1 + 3 padding zeros
        assert_eq!(&bmp[54..63], &[1, 2, 3, 4, 5, 6, 7, 8, 9]);
        assert_eq!(&bmp[63..66], &[0, 0, 0]);
        // Second scanline in file is y = 0 + 3 padding zeros
        assert_eq!(&bmp[66..75], &[10, 20, 30, 40, 50, 60, 70, 80, 90]);
        assert_eq!(&bmp[75..78], &[0, 0, 0]);
    }

    #[test]
    fn validate_wallpaper_source_rejects_unsupported_extensions_and_oversize_dims() {
        let dir = temp_test_dir("validate");

        // Missing file & directory rejected
        assert!(validate_wallpaper_source(&dir.join("missing.png")).is_err());
        assert!(validate_wallpaper_source(&dir).is_err());

        // Unsupported extensions rejected
        for name in ["script.exe", "notes.txt", "anim.gif", "vector.svg", "noext"] {
            let p = dir.join(name);
            fs::write(&p, b"dummy").unwrap();
            assert!(
                validate_wallpaper_source(&p).is_err(),
                "expected {name} to be rejected"
            );
        }

        // Case-insensitive supported extensions accepted
        for name in ["a.PNG", "b.jpg", "c.JPEG", "d.webp", "e.BmP"] {
            let p = dir.join(name);
            fs::write(&p, b"dummy").unwrap();
            assert!(
                validate_wallpaper_source(&p).is_ok(),
                "expected {name} to be accepted"
            );
        }

        // Dimension & OOM caps
        assert!(validate_wallpaper_dimensions(0, 1080).is_err());
        assert!(validate_wallpaper_dimensions(1920, 0).is_err());
        assert!(validate_wallpaper_dimensions(MAX_WALLPAPER_DIM + 1, 100).is_err());
        assert!(validate_wallpaper_dimensions(100, MAX_WALLPAPER_DIM + 1).is_err());
        // 10000 x 10000 x 3 = 300_000_000 > 256 MiB (268_435_456)
        assert!(validate_wallpaper_dimensions(10_000, 10_000).is_err());
        // 7680 x 4320 (8K) x 3 = 99_532_800 <= 256 MiB => accepted
        assert_eq!(
            validate_wallpaper_dimensions(7680, 4320).unwrap(),
            7680 * 4320 * 3
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn atomic_write_bmp_preserves_existing_file_on_write_error() {
        let dir = temp_test_dir("atomic");
        let dest = dir.join("wallpaper.bmp");
        let original = b"BM-ORIGINAL-WALLPAPER-DATA";
        fs::write(&dest, original).unwrap();

        let err = atomic_write_with(&dest, |file| {
            file.write_all(b"PARTIAL-CORRUPT")?;
            Err(std::io::Error::new(
                std::io::ErrorKind::WriteZero,
                "simulated disk full",
            ))
        });
        assert!(err.is_err());
        assert_eq!(fs::read(&dest).unwrap(), original);

        // Ensure no leftover temporary files remain in the directory
        let entries: Vec<PathBuf> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok().map(|entry| entry.path()))
            .collect();
        assert_eq!(entries, vec![dest.clone()]);

        // Happy-path atomic replacement overwrites cleanly
        let updated = b"BM-NEW-LOSSLESS-WALLPAPER";
        write_bmp_atomically(&dest, updated).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), updated);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn find_chalzwall_in_dirs_locates_exe_and_ignores_directories() {
        let dir = temp_test_dir("chalzwall");
        let decoy_dir = dir.join("decoy");
        let real_dir = dir.join("real");
        // Create a directory named "ChalzWall.exe" in decoy_dir — must be ignored!
        fs::create_dir_all(decoy_dir.join("ChalzWall.exe")).unwrap();
        fs::create_dir_all(&real_dir).unwrap();

        assert_eq!(find_chalzwall_in_dirs(std::slice::from_ref(&decoy_dir)), None);

        let exe = real_dir.join("ChalzWall.exe");
        fs::write(&exe, b"MZ").unwrap();
        assert_eq!(
            find_chalzwall_in_dirs(&[decoy_dir, real_dir]),
            Some(exe)
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn collect_absolute_path_dirs_skips_empty_and_relative_entries() {
        let joined = std::env::join_paths([
            Path::new(""),
            Path::new("."),
            Path::new("relative\\bin"),
            Path::new(r"C:\Tools\ChalzWall"),
            Path::new("subdir"),
            Path::new(r"D:\Apps\Bin"),
        ])
        .unwrap();
        let abs = collect_absolute_path_dirs(&joined);
        assert_eq!(
            abs,
            vec![
                PathBuf::from(r"C:\Tools\ChalzWall"),
                PathBuf::from(r"D:\Apps\Bin"),
            ]
        );
    }

    #[test]
    fn apply_wallpaper_fit_skips_stale_generation_inside_lock() {
        let latest_gen = Arc::new(AtomicU64::new(1));
        let applied = Arc::new(Mutex::new(Vec::<WallpaperFit>::new()));

        let (ready_tx, ready_rx) = mpsc::channel();
        let stale_latest = Arc::clone(&latest_gen);
        let stale_applied = Arc::clone(&applied);

        // Hold WALLPAPER_APPLY_LOCK while spawning the stale generation=1 worker so it blocks on the lock.
        let lock_guard = WALLPAPER_APPLY_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let handle = std::thread::spawn(move || {
            let _ = ready_tx.send(());
            apply_wallpaper_fit_guarded_with(WallpaperFit::Fill, 1, &stale_latest, |fit| {
                stale_applied.lock().unwrap().push(fit);
                Ok(())
            })
        });
        ready_rx.recv().unwrap();

        // Advance generation to 2 BEFORE releasing the lock.
        latest_gen.store(2, Ordering::Release);
        drop(lock_guard);

        let stale_outcome = handle.join().unwrap().unwrap();
        assert_eq!(stale_outcome, WallpaperFitApplyStatus::SkippedStale);
        assert!(applied.lock().unwrap().is_empty());

        // Now apply the latest generation=2 -> must execute and record Center only.
        let fresh_outcome = apply_wallpaper_fit_guarded_with(
            WallpaperFit::Center,
            2,
            &latest_gen,
            |fit| {
                applied.lock().unwrap().push(fit);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(fresh_outcome, WallpaperFitApplyStatus::Applied);
        assert_eq!(*applied.lock().unwrap(), vec![WallpaperFit::Center]);
    }

    #[test]
    fn apply_fit_fallback_does_not_overwrite_when_current_wallpaper_empty() {
        let dir = temp_test_dir("fit_fallback");
        let existing = dir.join("active.bmp");
        fs::write(&existing, b"BM").unwrap();

        // When SPI_GETDESKWALLPAPER is empty (None), fallback writes registry only and NEVER calls SPI_SETDESKWALLPAPER.
        let mut reg_calls = Vec::new();
        let mut spi_calls = Vec::new();
        apply_fit_fallback_with(
            WallpaperFit::Fit,
            None,
            |fit| {
                reg_calls.push(fit);
                Ok(())
            },
            |path| {
                spi_calls.push(path.to_path_buf());
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(reg_calls, vec![WallpaperFit::Fit]);
        assert!(spi_calls.is_empty());

        // When SPI_GETDESKWALLPAPER returns an existing wallpaper path, fallback re-applies that exact path.
        apply_fit_fallback_with(
            WallpaperFit::Center,
            Some(existing.clone()),
            |fit| {
                reg_calls.push(fit);
                Ok(())
            },
            |path| {
                spi_calls.push(path.to_path_buf());
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(reg_calls, vec![WallpaperFit::Fit, WallpaperFit::Center]);
        assert_eq!(spi_calls, vec![existing]);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn transcode_image_honors_exif_orientations_including_mirrored() {
        let dir = temp_test_dir("exif");
        // Stored 32x16 landscape image with 4 crisp solid-color quadrants (BGR):
        //   TL = Red   (0, 0, 255)   | TR = Green (0, 255, 0)
        //   BL = Blue  (255, 0, 0)   | BR = White (255, 255, 255)
        let (sw, sh) = (32u32, 16u32);
        let mut stored_bgr = vec![0u8; (sw * sh * 3) as usize];
        for y in 0..sh {
            for x in 0..sw {
                let color: [u8; 3] = match (x < sw / 2, y < sh / 2) {
                    (true, true) => [0, 0, 255],     // Red (TL)
                    (false, true) => [0, 255, 0],    // Green (TR)
                    (true, false) => [255, 0, 0],    // Blue (BL)
                    (false, false) => [255, 255, 255], // White (BR)
                };
                let idx = ((y * sw + x) * 3) as usize;
                stored_bgr[idx..idx + 3].copy_from_slice(&color);
            }
        }

        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        enum QuadColor {
            Red,
            Green,
            Blue,
            White,
        }
        fn classify((b, g, r): (u8, u8, u8)) -> QuadColor {
            if r > 190 && g > 190 && b > 190 {
                QuadColor::White
            } else if r > 180 && g < 75 && b < 75 {
                QuadColor::Red
            } else if g > 180 && r < 75 && b < 75 {
                QuadColor::Green
            } else if b > 180 && r < 75 && g < 75 {
                QuadColor::Blue
            } else {
                panic!("unexpected corner BGR=({b},{g},{r})");
            }
        }

        // Cases: (exif_orientation, expected_w, expected_h, [TL, TR, BL, BR])
        let cases = [
            // 2: Flip Horizontal -> 32x16, TL=Green, TR=Red, BL=White, BR=Blue
            (
                2u16,
                32i32,
                16i32,
                [QuadColor::Green, QuadColor::Red, QuadColor::White, QuadColor::Blue],
            ),
            // 3: Rotate 180 -> 32x16, TL=White, TR=Blue, BL=Green, BR=Red
            (
                3u16,
                32i32,
                16i32,
                [QuadColor::White, QuadColor::Blue, QuadColor::Green, QuadColor::Red],
            ),
            // 4: Flip Vertical -> 32x16, TL=Blue, TR=White, BL=Red, BR=Green
            (
                4u16,
                32i32,
                16i32,
                [QuadColor::Blue, QuadColor::White, QuadColor::Red, QuadColor::Green],
            ),
            // 5: Transpose -> 16x32, TL=Red, TR=Blue, BL=Green, BR=White
            (
                5u16,
                16i32,
                32i32,
                [QuadColor::Red, QuadColor::Blue, QuadColor::Green, QuadColor::White],
            ),
            // 6: Rotate 90 CW -> 16x32, TL=Blue, TR=Red, BL=White, BR=Green
            (
                6u16,
                16i32,
                32i32,
                [QuadColor::Blue, QuadColor::Red, QuadColor::White, QuadColor::Green],
            ),
            // 7: Transverse -> 16x32, TL=White, TR=Green, BL=Blue, BR=Red
            (
                7u16,
                16i32,
                32i32,
                [QuadColor::White, QuadColor::Green, QuadColor::Blue, QuadColor::Red],
            ),
            // 8: Rotate 270 CW (90 CCW) -> 16x32, TL=Green, TR=White, BL=Red, BR=Blue
            (
                8u16,
                16i32,
                32i32,
                [QuadColor::Green, QuadColor::White, QuadColor::Red, QuadColor::Blue],
            ),
        ];

        for (orientation, exp_w, exp_h, expected_corners) in cases {
            let jpg = dir.join(format!("orient_{orientation}.jpg"));
            let dst = dir.join(format!("orient_{orientation}.bmp"));
            write_wic_exif_jpeg(&jpg, sw, sh, &stored_bgr, orientation);
            transcode_image_to_lossless_bmp(&jpg, &dst).unwrap();

            let bmp = fs::read(&dst).unwrap();
            let out_w = i32::from_le_bytes(bmp[18..22].try_into().unwrap());
            let out_h = i32::from_le_bytes(bmp[22..26].try_into().unwrap());
            assert_eq!(
                (out_w, out_h),
                (exp_w, exp_h),
                "EXIF orientation {orientation} dimensions mismatch"
            );

            let tl = classify(read_bmp_pixel_bgr(&bmp, 3, 3));
            let tr = classify(read_bmp_pixel_bgr(&bmp, out_w as u32 - 4, 3));
            let bl = classify(read_bmp_pixel_bgr(&bmp, 3, out_h as u32 - 4));
            let br = classify(read_bmp_pixel_bgr(&bmp, out_w as u32 - 4, out_h as u32 - 4));
            assert_eq!(
                [tl, tr, bl, br],
                expected_corners,
                "EXIF orientation {orientation} corner pixels mismatch"
            );
        }

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn transcode_image_composites_transparent_rgba_png_over_black() {
        let dir = temp_test_dir("alpha");
        let src = dir.join("alpha.png");
        let dst = dir.join("alpha.bmp");

        // 4x1 straight 32bpp BGRA PNG:
        //   (0,0): transparent red   (B=0,   G=0,   R=255, A=0)   -> black (0, 0, 0)
        //   (1,0): semi-trans green  (B=0,   G=255, R=0,   A=128) -> ~(0, 128, 0)
        //   (2,0): opaque blue       (B=255, G=0,   R=0,   A=255) -> (255, 0, 0)
        //   (3,0): 25% white         (B=255, G=255, R=255, A=64)  -> ~(64, 64, 64)
        let bgra: Vec<u8> = vec![
            0, 0, 255, 0,
            0, 255, 0, 128,
            255, 0, 0, 255,
            255, 255, 255, 64,
        ];
        write_wic_bgra_png(&src, 4, 1, &bgra);
        transcode_image_to_lossless_bmp(&src, &dst).unwrap();

        let bmp = fs::read(&dst).unwrap();
        assert_eq!(i32::from_le_bytes(bmp[18..22].try_into().unwrap()), 4);
        assert_eq!(i32::from_le_bytes(bmp[22..26].try_into().unwrap()), 1);

        // Alpha 0 red -> must be pure black (0, 0, 0), never leaking red!
        assert_eq!(read_bmp_pixel_bgr(&bmp, 0, 0), (0, 0, 0));

        // Alpha 128 green -> blended ~128 green (not 255, not 0).
        let (b1, g1, r1) = read_bmp_pixel_bgr(&bmp, 1, 0);
        assert_eq!((b1, r1), (0, 0));
        assert!(
            (126..=130).contains(&g1),
            "expected semi-transparent green around 128, got {g1}"
        );

        // Opaque blue -> exact (255, 0, 0)
        assert_eq!(read_bmp_pixel_bgr(&bmp, 2, 0), (255, 0, 0));

        // 25% white -> ~(64, 64, 64)
        let (b3, g3, r3) = read_bmp_pixel_bgr(&bmp, 3, 0);
        assert!((62..=66).contains(&b3));
        assert!((62..=66).contains(&g3));
        assert!((62..=66).contains(&r3));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn transcode_image_to_lossless_bmp_decodes_real_png_via_wic() {
        let dir = temp_test_dir("wic");
        let src = dir.join("sample.png");
        let dst = dir.join("wallpaper.bmp");
        fs::write(
            &src,
            include_bytes!("../../assets/weather_icons/clear_day.png"),
        )
        .unwrap();

        transcode_image_to_lossless_bmp(&src, &dst).unwrap();
        let bmp = fs::read(&dst).unwrap();
        assert!(bmp.len() > 54);
        assert_eq!(&bmp[0..2], b"BM");
        assert_eq!(u16::from_le_bytes(bmp[28..30].try_into().unwrap()), 24);
        let w = i32::from_le_bytes(bmp[18..22].try_into().unwrap());
        let h = i32::from_le_bytes(bmp[22..26].try_into().unwrap());
        assert!(w > 0 && h > 0);
        assert_eq!(
            u32::from_le_bytes(bmp[2..6].try_into().unwrap()) as usize,
            bmp.len()
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn transcode_large_exif_orientation_6_jpeg_completes_fast() {
        let dir = temp_test_dir("exif_perf");
        let jpg = dir.join("photo_2000x1500_o6.jpg");
        let dst = dir.join("photo_1500x2000.bmp");
        let (sw, sh) = (2000u32, 1500u32);
        let mut stored_bgr = vec![0u8; (sw * sh * 3) as usize];
        // Stamp top-left corner red and bottom-left corner blue so orientation 6 puts blue at top-left.
        for y in 0..sh {
            for x in 0..sw {
                let color: [u8; 3] = if x < 100 && y < 100 {
                    [0, 0, 255] // Red (TL -> TR after 90 CW)
                } else if x < 100 && y >= sh - 100 {
                    [255, 0, 0] // Blue (BL -> TL after 90 CW)
                } else {
                    [32, 48, 64]
                };
                let idx = ((y * sw + x) * 3) as usize;
                stored_bgr[idx..idx + 3].copy_from_slice(&color);
            }
        }
        write_wic_exif_jpeg(&jpg, sw, sh, &stored_bgr, 6);

        let start = std::time::Instant::now();
        transcode_image_to_lossless_bmp(&jpg, &dst).unwrap();
        let elapsed = start.elapsed();
        eprintln!(
            "[wallpaper perf] 2000x1500 EXIF-6 JPEG -> 1500x2000 BMP took {} ms",
            elapsed.as_millis()
        );

        assert!(
            elapsed < std::time::Duration::from_secs(5),
            "expected cached WIC flip-rotator under 5s, took {} ms",
            elapsed.as_millis()
        );
        let bmp = fs::read(&dst).unwrap();
        assert_eq!(i32::from_le_bytes(bmp[18..22].try_into().unwrap()), 1500);
        assert_eq!(i32::from_le_bytes(bmp[22..26].try_into().unwrap()), 2000);
        // Verify rotated corners: TL is Blue, TR is Red
        let (tl_b, tl_g, tl_r) = read_bmp_pixel_bgr(&bmp, 20, 20);
        assert!(tl_b > 180 && tl_g < 75 && tl_r < 75, "expected TL blue, got ({tl_b},{tl_g},{tl_r})");
        let (tr_b, tr_g, tr_r) = read_bmp_pixel_bgr(&bmp, 1480, 20);
        assert!(tr_r > 180 && tr_g < 75 && tr_b < 75, "expected TR red, got ({tr_b},{tr_g},{tr_r})");

        let _ = fs::remove_dir_all(&dir);
    }
}
