//! Yazdırma ve PDF. Kullandığı kitaplıklar ancak yazdırma istenince yüklenir.
use crate::{sayfa, system_dll, view::View};
use std::path::{Path, PathBuf};
use windows::core::{w, Error, Interface, HRESULT, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_F;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::{CLSID_WICImagingFactory, IWICImagingFactory};
use windows::Win32::Graphics::Printing::PrintTicket::*;
use windows::Win32::Storage::Xps::Printing::*;
use windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal;
use windows::Win32::System::Com::*;
use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows::Win32::UI::Controls::Dialogs::*;
use windows::Win32::UI::Shell::SHCreateStreamOnFileEx;

const MARGIN: f32 = 64.0;

pub struct Job {
    printer: HSTRING,
    /// Yazdırma penceresinde seçilenler (kâğıt, yön, kopya); boşsa yazıcının varsayılanı
    devmode: Vec<u8>,
    out: Option<PathBuf>,
}

impl Job {
    pub fn pdf(out: PathBuf) -> Job {
        Job { printer: "Microsoft Print to PDF".into(), devmode: vec![], out: Some(out) }
    }
}

/// Windows'un yazdırma penceresi; vazgeçilirse `None`.
pub fn choose(hwnd: HWND) -> Option<Job> {
    system_dll(w!("comdlg32.dll"))?;
    unsafe {
        let mut d = PRINTDLGEXW {
            lStructSize: size_of::<PRINTDLGEXW>() as u32,
            hwndOwner: hwnd,
            Flags: PD_NOPAGENUMS | PD_NOSELECTION | PD_NOCURRENTPAGE | PD_USEDEVMODECOPIESANDCOLLATE,
            nCopies: 1,
            nStartPage: u32::MAX, // START_PAGE_GENERAL
            ..Default::default()
        };
        let shown = PrintDlgExW(&mut d);
        let mut job = None;
        if shown.is_ok() && d.dwResultAction == PD_RESULT_PRINT {
            let names = GlobalLock(d.hDevNames) as *const DEVNAMES;
            let mode = GlobalLock(d.hDevMode) as *const DEVMODEW;
            if !names.is_null() && !mode.is_null() {
                let printer = PCWSTR((names as *const u16).add((*names).wDeviceOffset as usize));
                let size = (*mode).dmSize as usize + (*mode).dmDriverExtra as usize;
                job = Some(Job {
                    printer: HSTRING::from_wide(printer.as_wide()),
                    devmode: std::slice::from_raw_parts(mode as *const u8, size).to_vec(),
                    out: None,
                });
            }
            let _ = GlobalUnlock(d.hDevNames);
            let _ = GlobalUnlock(d.hDevMode);
        }
        for h in [d.hDevNames, d.hDevMode] {
            if !h.is_invalid() {
                let _ = GlobalFree(Some(h));
            }
        }
        job
    }
}

/// Kendi iş parçacığında çalışır. Kullanıcı "Farklı kaydet"te vazgeçerse hata sayılmaz.
pub fn run(job: &Job, path: &Path, font: u8) -> Result<()> {
    for dll in [w!("d3d11.dll"), w!("prntvpt.dll")] {
        system_dll(dll).ok_or_else(Error::from_win32)?;
    }
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let done = send(job, path, font);
        CoUninitialize();
        match done {
            Err(e) if e.code() == HRESULT::from(ERROR_CANCELLED) || e.code() == E_ABORT || e.code() == HRESULT::from(ERROR_PRINT_CANCELLED) => Ok(()),
            r => r,
        }
    }
}

unsafe fn send(job: &Job, path: &Path, font: u8) -> Result<()> {
    let doc = crate::read(path).doc.map_err(|_| Error::from(ERROR_FILE_NOT_FOUND))?;
    let mode = (!job.devmode.is_empty()).then_some(job.devmode.as_ptr());
    let size = page_size(&job.printer, mode);
    let mut view = View::for_print(doc, font, size, MARGIN)?;

    // Ekran kartı yerine yazılım: yazdırmada hız farkı yok, uyumluluk daha iyi.
    let mut d3d = None;
    D3D11CreateDevice(None, D3D_DRIVER_TYPE_WARP, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut d3d), None, None)?;
    let dxgi: IDXGIDevice = d3d.ok_or(Error::from(E_FAIL))?.cast()?;
    let device = view.factory().cast::<ID2D1Factory1>()?.CreateDevice(&dxgi)?;
    let dc = device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
    view.attach(dc.cast()?)?;
    let items = view.items()?;
    let pages = sayfa::paginate(&items, size.1 - 2.0 * MARGIN);

    let name = HSTRING::from(path.file_name().unwrap_or_default());
    let ticket = mode.map(|m| ticket(&job.printer, m, job.devmode.len())).transpose()?;
    let out = match &job.out {
        Some(p) => Some(SHCreateStreamOnFileEx(&HSTRING::from(p.as_path()), (STGM_CREATE | STGM_WRITE).0, 0x80, true, None)?),
        None => None,
    };
    let factory: IPrintDocumentPackageTargetFactory = CoCreateInstance(&PrintDocumentPackageTargetFactory, None, CLSCTX_INPROC_SERVER)?;
    let target = factory.CreateDocumentPackageTargetForPrintJob(&job.printer, &name, out.as_ref(), ticket.as_ref())?;
    let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
    let control = device.CreatePrintControl(&wic, &target, None)?;
    for (i, parts) in pages.iter().enumerate() {
        let list = dc.CreateCommandList()?;
        dc.SetTarget(&list);
        dc.BeginDraw();
        let drawn = view.draw_page(parts, &format!("{} / {}", i + 1, pages.len()));
        dc.EndDraw(None, None)?;
        drawn?;
        list.Close()?;
        control.AddPage(&list, D2D_SIZE_F { width: size.0, height: size.1 }, None, None, None)?;
    }
    control.Close()
}

/// Kâğıt boyutu, 1/96 inç. Okunamazsa A4.
unsafe fn page_size(printer: &HSTRING, mode: Option<*const u8>) -> (f32, f32) {
    let dc = CreateDCW(None, printer, None, mode.map(|m| m as *const DEVMODEW));
    let caps = |i| GetDeviceCaps(Some(dc), i) as f32;
    let (w, h) = (caps(PHYSICALWIDTH) / caps(LOGPIXELSX) * 96.0, caps(PHYSICALHEIGHT) / caps(LOGPIXELSY) * 96.0);
    let _ = DeleteDC(dc);
    if w > 200.0 && h > 200.0 { (w, h) } else { (793.7, 1122.5) }
}

unsafe fn ticket(printer: &HSTRING, mode: *const u8, size: usize) -> Result<IStream> {
    let s = CreateStreamOnHGlobal(HGLOBAL::default(), true)?;
    let p = PTOpenProvider(printer, 1)?;
    let r = PTConvertDevModeToPrintTicket(p, size as u32, mode as *const DEVMODEA, kPTJobScope, &s);
    let _ = PTCloseProvider(p);
    r?;
    s.Seek(0, STREAM_SEEK_SET, None)?;
    Ok(s)
}

