//! Pictures to files with the Windows Imaging Component: part of Windows, so
//! no third-party encoder ships in the client. JPEG for frames, PNG for the
//! screenshots the user keeps.

use std::mem::ManuallyDrop;

use windows::Win32::Foundation::HGLOBAL;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatJpeg, GUID_ContainerFormatPng, GUID_WICPixelFormat24bppBGR,
    IWICBitmapFrameEncode, IWICImagingFactory, WICBitmapEncoderNoCache,
};
use windows::Win32::System::Com::StructuredStorage::{CreateStreamOnHGlobal, IPropertyBag2, PROPBAG2};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, STATFLAG_NONAME, STATSTG, STREAM_SEEK_SET};
use windows::Win32::System::Variant::{VARIANT, VARIANT_0, VARIANT_0_0, VARIANT_0_0_0, VT_R4};
use windows::core::{GUID, PWSTR, w};

use crate::frame::{Bgra, to_bgr24};

/// Same quality as the macOS client's frames.
pub const QUALITY: f32 = 0.7;

pub struct Jpeg {
    factory: IWICImagingFactory,
}

fn err(what: &str) -> impl Fn(windows::core::Error) -> String + '_ {
    move |e| format!("picture: {what}: {e}")
}

fn factory() -> Result<IWICImagingFactory, String> {
    // SAFETY: COM is initialized on the calling thread.
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.map_err(err("factory"))
}

/// A lossless picture, as Windows' own screenshots are.
pub fn png(img: &Bgra) -> Result<Vec<u8>, String> {
    encode(&factory()?, &GUID_ContainerFormatPng, None, img)
}

impl Jpeg {
    pub fn new() -> Result<Jpeg, String> {
        Ok(Jpeg { factory: factory()? })
    }

    pub fn encode(&self, img: &Bgra) -> Result<Vec<u8>, String> {
        let out = encode(&self.factory, &GUID_ContainerFormatJpeg, Some(QUALITY), img)?;
        if out.len() < 4 || out[..2] != [0xFF, 0xD8] {
            return Err("picture: the encoder wrote no JPEG".into());
        }
        Ok(out)
    }
}

/// One picture as a whole file in memory. `quality`: JPEG only.
fn encode(factory: &IWICImagingFactory, container: &GUID, quality: Option<f32>, img: &Bgra) -> Result<Vec<u8>, String> {
    let (stride, rows) = to_bgr24(img);
    // SAFETY: every pointer below is valid for its call; COM objects are
    // released when they drop.
    unsafe {
        let stream = CreateStreamOnHGlobal(HGLOBAL::default(), true).map_err(err("stream"))?;
        let encoder = factory
            .CreateEncoder(container, std::ptr::null())
            .map_err(err("encoder"))?;
        encoder
            .Initialize(&stream, WICBitmapEncoderNoCache)
            .map_err(err("init"))?;
        let mut frame: Option<IWICBitmapFrameEncode> = None;
        let mut props: Option<IPropertyBag2> = None;
        encoder.CreateNewFrame(&mut frame, &mut props).map_err(err("frame"))?;
        let frame = frame.ok_or("picture: no frame")?;
        if let (Some(props), Some(quality)) = (&props, quality) {
            let name = w!("ImageQuality");
            let bag = PROPBAG2 {
                pstrName: PWSTR(name.as_ptr() as *mut u16),
                ..Default::default()
            };
            let value = VARIANT {
                Anonymous: VARIANT_0 {
                    Anonymous: ManuallyDrop::new(VARIANT_0_0 {
                        vt: VT_R4,
                        Anonymous: VARIANT_0_0_0 { fltVal: quality },
                        ..Default::default()
                    }),
                },
            };
            props.Write(1, &bag, &value).map_err(err("quality"))?;
        }
        frame.Initialize(props.as_ref()).map_err(err("frame init"))?;
        frame.SetSize(img.width, img.height).map_err(err("size"))?;
        let mut format: GUID = GUID_WICPixelFormat24bppBGR;
        frame.SetPixelFormat(&mut format).map_err(err("format"))?;
        if format != GUID_WICPixelFormat24bppBGR {
            return Err("picture: the encoder refused 24-bit BGR".into());
        }
        frame.WritePixels(img.height, stride, &rows).map_err(err("pixels"))?;
        frame.Commit().map_err(err("frame commit"))?;
        encoder.Commit().map_err(err("commit"))?;

        let mut stat = STATSTG::default();
        stream.Stat(&mut stat, STATFLAG_NONAME).map_err(err("stat"))?;
        let len = usize::try_from(stat.cbSize).map_err(|_| "picture: too large")?;
        stream.Seek(0, STREAM_SEEK_SET, None).map_err(err("seek"))?;
        let mut out = vec![0u8; len];
        let mut read = 0u32;
        stream
            .Read(out.as_mut_ptr().cast(), len as u32, Some(&mut read))
            .ok()
            .map_err(err("read"))?;
        out.truncate(read as usize);
        if out.is_empty() {
            return Err("picture: the encoder wrote nothing".into());
        }
        Ok(out)
    }
}
