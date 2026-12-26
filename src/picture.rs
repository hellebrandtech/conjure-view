//! The camera button: a picture of the window goes to the clipboard and to Pictures\conjure.

use std::path::PathBuf;
use std::time::Duration;

use windows::Win32::Foundation::{GENERIC_READ, HANDLE};
use windows::Win32::Graphics::Gdi::BITMAPINFOHEADER;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::CF_DIB;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Shell::{FOLDERID_Pictures, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
use windows::core::{HSTRING, Result, w};

/// Call this on a thread of its own: it sets up COM and may wait for the clipboard.
pub fn keep(png: &[u8]) -> Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let file = file_name()?;
        std::fs::write(&file, png)?;
        copy(png, &bitmap(&file)?)
    }
}

unsafe fn file_name() -> Result<PathBuf> {
    unsafe {
        let pictures = SHGetKnownFolderPath(&FOLDERID_Pictures, KF_FLAG_DEFAULT, None)?;
        let folder = PathBuf::from(pictures.to_hstring().to_os_string()).join("conjure");
        CoTaskMemFree(Some(pictures.0 as _));
        std::fs::create_dir_all(&folder)?;
        let t = GetLocalTime();
        Ok(folder.join(format!(
            "conjure {}-{:02}-{:02} {:02}.{:02}.{:02}.{:03}.png",
            t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds
        )))
    }
}

/// The picture as the plain bitmap that every program can paste.
unsafe fn bitmap(file: &PathBuf) -> Result<Vec<u8>> {
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let decoder = wic.CreateDecoderFromFilename(
            &HSTRING::from(file.as_os_str()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand,
        )?;
        let image = wic.CreateFormatConverter()?;
        image.Initialize(
            &decoder.GetFrame(0)?, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let (mut width, mut height) = (0, 0);
        image.GetSize(&mut width, &mut height)?;
        let row = width as usize * 4;
        let mut pixels = vec![0; row * height as usize];
        image.CopyPixels(std::ptr::null(), row as u32, &mut pixels)?;

        let header = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: height as i32,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        let header = std::slice::from_raw_parts(&raw const header as *const u8, size_of_val(&header));
        // This format stores the bottom row first.
        Ok(header.iter().chain(pixels.chunks(row).rev().flatten()).copied().collect())
    }
}

unsafe fn copy(png: &[u8], bitmap: &[u8]) -> Result<()> {
    unsafe {
        // Another program may be holding the clipboard for a moment.
        let mut tries = 0;
        while let Err(e) = OpenClipboard(None) {
            tries += 1;
            if tries == 20 {
                return Err(e);
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        let done = EmptyClipboard()
            .and_then(|_| put(CF_DIB.0 as u32, bitmap))
            .and_then(|_| put(RegisterClipboardFormatW(w!("PNG")), png));
        CloseClipboard()?;
        done
    }
}

unsafe fn put(format: u32, bytes: &[u8]) -> Result<()> {
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), GlobalLock(memory) as *mut u8, bytes.len());
        let _ = GlobalUnlock(memory);
        // The clipboard owns the memory from here.
        SetClipboardData(format, Some(HANDLE(memory.0))).map(drop)
    }
}
