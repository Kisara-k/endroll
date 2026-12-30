//! H.264 and AAC into an MP4 file with Media Foundation, after wcap's encoder (public domain).
//!
//! While recording the file is a fragmented MP4: what is written stays playable whatever happens. At
//! the end its contents are copied, not encoded again, into an ordinary MP4, which every editor reads.

use std::path::Path;
use std::time::{Duration, Instant};

use end_core::recording::VideoQuality;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::core::{GUID, HSTRING, Interface, Result};

use crate::gpu::Gpu;
use crate::pace::SECOND;
use crate::sound;

/// Frames that wait for the encoder at most.
const FRAMES: u32 = 12;
/// How long a full encoder is waited for before a frame is left out.
const PATIENCE: Duration = Duration::from_millis(100);
const AAC_BYTES_PER_SECOND: u32 = 24_000;

pub struct Plan {
    pub size: (u32, u32),
    pub fps: u32,
    pub quality: VideoQuality,
    pub sound: bool,
    /// On the graphics chip, or on the processor with Microsoft's encoder.
    pub hardware: bool,
}

pub struct Encoder {
    writer: IMFSinkWriter,
    frames: IMFVideoSampleAllocatorEx,
    video: u32,
    audio: Option<u32>,
    duration: i64,
    /// The next frame follows a gap.
    gap: bool,
    pub written: u64,
    pub left_out: u64,
}

fn pair(high: u32, low: u32) -> u64 {
    u64::from(high) << 32 | u64::from(low)
}

fn attributes(n: u32) -> Result<IMFAttributes> {
    let mut made = None;
    // SAFETY: valid out-pointer.
    unsafe { MFCreateAttributes(&mut made, n)? };
    Ok(made.unwrap())
}

/// Average bits per second for encoders without a quality mode: wcap's 8 Mbit/s for Full HD at 30.
fn bitrate(plan: &Plan) -> u32 {
    let pixels = f64::from(plan.size.0) * f64::from(plan.size.1) * f64::from(plan.fps);
    let bits = match plan.quality {
        VideoQuality::Standard => 0.13,
        VideoQuality::High => 0.32,
    };
    (pixels * bits).clamp(1_000_000.0, 100_000_000.0) as u32
}

/// Whether there is an encoder: some drivers let the writer be made all the same.
fn has_encoder(gpu: &Gpu, hardware: bool) -> Result<bool> {
    let kind = |sub| MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: sub,
    };
    let (input, output) = (kind(MFVideoFormat_NV12), kind(MFVideoFormat_H264));
    let attributes = attributes(1)?;
    // SAFETY: the list is freed as documented; each entry is owned by us.
    unsafe {
        let mut flags = MFT_ENUM_FLAG_SORTANDFILTER;
        if hardware {
            let luid = std::slice::from_raw_parts((&raw const gpu.luid).cast::<u8>(), 8);
            attributes.SetBlob(&MFT_ENUM_ADAPTER_LUID, luid)?;
            flags |= MFT_ENUM_FLAG_ASYNCMFT | MFT_ENUM_FLAG_HARDWARE;
        } else {
            flags |= MFT_ENUM_FLAG_SYNCMFT;
        }
        let (mut list, mut n) = (std::ptr::null_mut::<Option<IMFActivate>>(), 0);
        MFTEnum2(
            MFT_CATEGORY_VIDEO_ENCODER,
            flags,
            Some(&input),
            Some(&output),
            &attributes,
            &mut list,
            &mut n,
        )?;
        if !list.is_null() {
            for i in 0..n as usize {
                drop(list.add(i).read());
            }
            CoTaskMemFree(Some(list.cast()));
        }
        Ok(n > 0)
    }
}

fn video_type(plan: &Plan, sub: &GUID) -> Result<IMFMediaType> {
    // SAFETY: plain setters.
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, sub)?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        t.SetUINT64(&MF_MT_FRAME_RATE, pair(plan.fps, 1))?;
        t.SetUINT64(&MF_MT_FRAME_SIZE, pair(plan.size.0, plan.size.1))?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
        // Said in both types, so that no player has to guess the colours.
        t.SetUINT32(
            &MF_MT_VIDEO_CHROMA_SITING,
            MFVideoChromaSubsampling_MPEG2.0 as u32,
        )?;
        t.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
        t.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
        t.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
        t.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
        Ok(t)
    }
}

fn audio_type(sub: &GUID) -> Result<IMFMediaType> {
    // SAFETY: plain setters.
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        t.SetGUID(&MF_MT_SUBTYPE, sub)?;
        t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, sound::RATE as u32)?;
        t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, sound::CHANNELS as u32)?;
        Ok(t)
    }
}

/// How the encoder decides about bits.
#[derive(Clone, Copy, PartialEq)]
enum Rate {
    /// A still page costs next to nothing and a film gets what it needs. This is what OBS Studio's
    /// "high quality" presets do.
    Quality,
    /// So many bits on average: wcap's way, which every encoder has.
    Average,
}

/// Given to the encoder together with its input type. Later is too late: NVIDIA's encoder takes new
/// settings, but the file already has the description of the picture for the old ones.
fn settings(plan: &Plan, rate: Rate) -> Result<IMFAttributes> {
    let set = attributes(6)?;
    // SAFETY: plain setters.
    unsafe {
        match rate {
            Rate::Quality => {
                // About the quantizers 23 and 18, near those of OBS Studio (23 and 16).
                let quality = match plan.quality {
                    VideoQuality::Standard => 76,
                    VideoQuality::High => 91,
                };
                set.SetUINT32(&CODECAPI_AVEncCommonRateControlMode, QUALITY_MODE)?;
                set.SetUINT32(&CODECAPI_AVEncCommonQuality, quality)?;
            }
            Rate::Average => {
                let mode = eAVEncCommonRateControlMode_UnconstrainedVBR.0 as u32;
                set.SetUINT32(&CODECAPI_AVEncCommonRateControlMode, mode)?;
                set.SetUINT32(&CODECAPI_AVEncCommonMeanBitRate, bitrate(plan))?;
            }
        }
        // A full picture every two seconds: editors jump quickly.
        set.SetUINT32(&CODECAPI_AVEncMPVGOPSize, 2 * plan.fps)?;
        set.SetUINT32(&CODECAPI_AVEncMPVDefaultBPictureCount, 2)?;
    }
    Ok(set)
}

const QUALITY_MODE: u32 = eAVEncCommonRateControlMode_Quality.0 as u32;

/// Whether the encoder really works by quality; those that cannot ignore the wish.
fn by_quality(writer: &IMFSinkWriter, stream: u32) -> bool {
    // SAFETY: the pointer receives an owned interface; the value is a plain number.
    unsafe {
        let mut raw = std::ptr::null_mut();
        writer
            .GetServiceForStream(stream, &GUID::zeroed(), &ICodecAPI::IID, &mut raw)
            .and_then(|()| ICodecAPI::from_raw(raw).GetValue(&CODECAPI_AVEncCommonRateControlMode))
            .and_then(|v| u32::try_from(&v))
            .is_ok_and(|mode| mode == QUALITY_MODE)
    }
}

impl Encoder {
    pub fn new(gpu: &Gpu, path: &Path, plan: &Plan) -> std::result::Result<Self, String> {
        if !has_encoder(gpu, plan.hardware).map_err(|e| e.to_string())? {
            return Err("no encoder".into());
        }
        let made = Self::open(gpu, path, plan, Rate::Quality)
            .or_else(|_| Self::open(gpu, path, plan, Rate::Average))
            .map_err(|e| e.to_string());
        if made.is_err() {
            let _ = std::fs::remove_file(path);
        }
        made
    }

    fn open(gpu: &Gpu, path: &Path, plan: &Plan, rate: Rate) -> Result<Self> {
        // SAFETY: Media Foundation is started; everything passed lives through its call.
        unsafe {
            let mut manager: Option<IMFDXGIDeviceManager> = None;
            let mut token = 0;
            MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
            let manager = manager.unwrap();
            manager.ResetDevice(&gpu.device, token)?;

            let options = attributes(4)?;
            if plan.hardware {
                options.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
                options.SetUnknown(&MF_SINK_WRITER_D3D_MANAGER, &manager)?;
            }
            options.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
            options.SetGUID(
                &MF_TRANSCODE_CONTAINERTYPE,
                &MFTranscodeContainerType_FMPEG4,
            )?;
            let writer = MFCreateSinkWriterFromURL(&HSTRING::from(path), None, &options)?;

            let output = video_type(plan, &MFVideoFormat_H264)?;
            output.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
            output.SetUINT32(&MF_MT_AVG_BITRATE, bitrate(plan))?;
            let video = writer.AddStream(&output)?;
            let input = video_type(plan, &MFVideoFormat_NV12)?;
            writer.SetInputMediaType(video, &input, &settings(plan, rate)?)?;
            if rate == Rate::Quality && !by_quality(&writer, video) {
                return Err(MF_E_UNSUPPORTED_RATE.into());
            }

            let audio = if plan.sound {
                let output = audio_type(&MFAudioFormat_AAC)?;
                output.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, AAC_BYTES_PER_SECOND)?;
                let audio = writer.AddStream(&output)?;
                let pcm = audio_type(&MFAudioFormat_PCM)?;
                pcm.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, sound::BLOCK as u32)?;
                pcm.SetUINT32(
                    &MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
                    (sound::BLOCK * sound::RATE as usize) as u32,
                )?;
                writer.SetInputMediaType(audio, &pcm, None)?;
                Some(audio)
            } else {
                None
            };

            // The pool of frames is Media Foundation's own: one comes back when the encoder is done
            // with it.
            let mut raw = std::ptr::null_mut();
            MFCreateVideoSampleAllocatorEx(&IMFVideoSampleAllocatorEx::IID, &mut raw)?;
            let frames = IMFVideoSampleAllocatorEx::from_raw(raw);
            frames.SetDirectXManager(&manager)?;
            let use_ = attributes(2)?;
            use_.SetUINT32(
                &MF_SA_D3D11_BINDFLAGS,
                (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_VIDEO_ENCODER.0) as u32,
            )?;
            use_.SetUINT32(&MF_SA_D3D11_USAGE, D3D11_USAGE_DEFAULT.0 as u32)?;
            frames.InitializeSampleAllocatorEx(4, FRAMES, &use_, &input)?;

            writer.BeginWriting()?;
            Ok(Self {
                writer,
                frames,
                video,
                audio,
                duration: SECOND / i64::from(plan.fps),
                gap: false,
                written: 0,
                left_out: 0,
            })
        }
    }

    /// Send a frame that `draw` fills. When the encoder cannot keep up it is left out.
    pub fn frame(
        &mut self,
        at: i64,
        draw: impl FnOnce(&ID3D11Texture2D, u32) -> Result<()>,
    ) -> Result<()> {
        // SAFETY: plain calls on live objects.
        unsafe {
            let since = Instant::now();
            let sample = loop {
                match self.frames.AllocateSample() {
                    Ok(sample) => break sample,
                    Err(e) if e.code() == MF_E_SAMPLEALLOCATOR_EMPTY => {
                        if since.elapsed() > PATIENCE {
                            self.left_out += 1;
                            self.gap = true;
                            return self.writer.SendStreamTick(self.video, at);
                        }
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    Err(e) => return Err(e),
                }
            };
            let buffer = sample.GetBufferByIndex(0)?;
            let surface: IMFDXGIBuffer = buffer.cast()?;
            let mut raw = std::ptr::null_mut();
            surface.GetResource(&ID3D11Texture2D::IID, &mut raw)?;
            let texture = ID3D11Texture2D::from_raw(raw);
            draw(&texture, surface.GetSubresourceIndex()?)?;
            // A new surface counts as empty until its length is said.
            buffer.SetCurrentLength(buffer.cast::<IMF2DBuffer>()?.GetContiguousLength()?)?;
            sample.SetSampleTime(at)?;
            sample.SetSampleDuration(self.duration)?;
            if std::mem::take(&mut self.gap) {
                sample.SetUINT32(&MFSampleExtension_Discontinuity, 1)?;
            } else {
                let _ = sample.DeleteItem(&MFSampleExtension_Discontinuity);
            }
            self.writer.WriteSample(self.video, &sample)?;
        }
        self.written += 1;
        Ok(())
    }

    pub fn sound(&mut self, block: &sound::Block) -> Result<()> {
        let Some(stream) = self.audio else {
            return Ok(());
        };
        let bytes = block.samples.len() * 2;
        // SAFETY: the buffer has the size asked for and is unlocked again.
        unsafe {
            let buffer = MFCreateMemoryBuffer(bytes as u32)?;
            let mut to = std::ptr::null_mut();
            buffer.Lock(&mut to, None, None)?;
            std::ptr::copy_nonoverlapping(block.samples.as_ptr().cast::<u8>(), to, bytes);
            buffer.Unlock()?;
            buffer.SetCurrentLength(bytes as u32)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(sound::time_of(block.at))?;
            sample.SetSampleDuration(sound::time_of(
                (block.samples.len() / sound::CHANNELS) as i64,
            ))?;
            self.writer.WriteSample(stream, &sample)
        }
    }

    pub fn finish(self) -> Result<()> {
        // SAFETY: the last use of the writer.
        unsafe { self.writer.Finalize() }
    }
}

/// Copy a recording into an ordinary MP4 without encoding it again. Returns its length in seconds.
pub fn finish_file(from: &Path, to: &Path) -> Result<f64> {
    // SAFETY: as above.
    unsafe {
        let options = attributes(1)?;
        options.SetUINT32(&MF_READWRITE_DISABLE_CONVERTERS, 1)?;
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(from), &options)?;
        let target = attributes(2)?;
        target.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4)?;
        target.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
        let writer = MFCreateSinkWriterFromURL(&HSTRING::from(to), None, &target)?;
        reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, true)?;
        let mut streams = Vec::new();
        while let Ok(kind) = reader.GetNativeMediaType(streams.len() as u32, 0) {
            let out = writer.AddStream(&kind)?;
            writer.SetInputMediaType(out, &kind, None)?;
            streams.push(out);
        }
        writer.BeginWriting()?;
        let (mut open, mut length) = (streams.len(), 0i64);
        while open > 0 {
            let (mut stream, mut flags, mut sample) = (0, 0, None);
            reader.ReadSample(
                MF_SOURCE_READER_ANY_STREAM.0 as u32,
                0,
                Some(&mut stream),
                Some(&mut flags),
                None,
                Some(&mut sample),
            )?;
            if let Some(sample) = sample {
                let end = sample.GetSampleTime()? + sample.GetSampleDuration().unwrap_or(0);
                length = length.max(end);
                writer.WriteSample(streams[stream as usize], &sample)?;
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                open -= 1;
            }
        }
        writer.Finalize()?;
        Ok(length as f64 / SECOND as f64)
    }
}
