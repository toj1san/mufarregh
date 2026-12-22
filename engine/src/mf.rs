//! Media Foundation: احتياطي للصيغ التي لا تقرؤها Symphonia (wma, amr, avi, HE-AAC…).
use std::{os::windows::ffi::OsStrExt, path::Path};
use windows::{core::PCWSTR, Win32::{Media::MediaFoundation::*, System::Com::*}};

pub fn decode(path: &Path) -> windows::core::Result<Vec<f32>> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_LITE)?;
        let r = read(path);
        let _ = MFShutdown();
        r
    }
}

unsafe fn read(path: &Path) -> windows::core::Result<Vec<f32>> {
    let w: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let rd = MFCreateSourceReaderFromURL(PCWSTR(w.as_ptr()), None)?;
    let st = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
    rd.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
    rd.SetStreamSelection(st, true)?;
    let mt = MFCreateMediaType()?;
    mt.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
    mt.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_Float)?;
    mt.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 1)?;
    mt.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, crate::audio::SR as u32)?;
    mt.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 32)?;
    mt.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
    mt.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, crate::audio::SR as u32 * 4)?;
    rd.SetCurrentMediaType(st, None, &mt)?;
    let mut out = Vec::new();
    loop {
        let (mut flags, mut s) = (0u32, None);
        rd.ReadSample(st, 0, None, Some(&mut flags), None, Some(&mut s))?;
        if let Some(s) = s {
            let b = s.ConvertToContiguousBuffer()?;
            let (mut p, mut n) = (std::ptr::null_mut(), 0u32);
            b.Lock(&mut p, None, Some(&mut n))?;
            out.extend(std::slice::from_raw_parts(p, n as usize).chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])));
            b.Unlock()?;
        }
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
            return Ok(out);
        }
    }
}
