use std::io::Cursor;
use std::rc::Rc;
use std::time::Instant;

use anyhow::{Context, Result, anyhow, ensure};
use pipewire as pw;
use pw::properties::properties;
use pw::spa;
use pw::stream::{Stream, StreamBox, StreamFlags, StreamListener, StreamState};
use spa::buffer::ChunkFlags;
use spa::param::audio::{AudioFormat, AudioInfoRaw};
use spa::param::format::{MediaSubtype, MediaType};
use spa::param::{ParamType, format_utils};
use spa::pod::{Object, Pod, Value, serialize::PodSerializer};

use super::{Events, signal::rms_db};

pub(super) fn create_stream(core: &pw::core::Core, serial: u64) -> Result<StreamBox<'_>> {
    let props = properties! {
        *pw::keys::MEDIA_TYPE => "Audio",
        *pw::keys::MEDIA_CATEGORY => "Capture",
        *pw::keys::MEDIA_ROLE => "Game",
        *pw::keys::TARGET_OBJECT => serial.to_string(),
        "node.dont-fallback" => "true",
    };
    StreamBox::new(core, "fisherwatch", props).context("Cannot create capture stream")
}

pub(super) fn connect(stream: &Stream) -> Result<()> {
    let mut info = AudioInfoRaw::new();
    info.set_format(AudioFormat::F32LE);
    let format = Value::Object(Object {
        type_: spa::utils::SpaTypes::ObjectParamFormat.as_raw(),
        id: ParamType::EnumFormat.as_raw(),
        properties: info.into(),
    });
    let (bytes, _) = PodSerializer::serialize(Cursor::new(Vec::new()), &format)
        .map_err(|error| anyhow!("Cannot encode capture format: {error:?}"))?;
    let param = Pod::from_bytes(bytes.get_ref()).context("Invalid capture format")?;
    // No RT_PROCESS: PipeWire dispatches all three callbacks on our loop, so
    // format changes cannot race sample processing or listener destruction.
    stream
        .connect(
            spa::utils::Direction::Input,
            None,
            StreamFlags::AUTOCONNECT | StreamFlags::MAP_BUFFERS | StreamFlags::DONT_RECONNECT,
            &mut [param],
        )
        .context("Cannot connect capture stream")
}

pub(super) struct Capture {
    events: Rc<Events>,
    channels: usize,
}

pub(super) fn subscribe(stream: &Stream, events: Rc<Events>) -> Result<StreamListener<Capture>> {
    stream
        .add_local_listener_with_user_data(Capture {
            events,
            channels: 0,
        })
        .state_changed(|_, capture, _, state| {
            let error = match state {
                StreamState::Error(reason) => anyhow!("Capture failed: {reason}"),
                StreamState::Unconnected => anyhow!("Capture disconnected"),
                StreamState::Paused if capture.events.last_frame.get().is_some() => {
                    anyhow!("Capture paused")
                }
                _ => return,
            };
            capture.events.fail(error);
        })
        .param_changed(|_, capture, id, param| {
            if id != ParamType::Format.as_raw() {
                return;
            }
            let Some(param) = param else {
                capture.channels = 0;
                return;
            };
            match parse_format(param) {
                Ok(info) => {
                    capture.channels = info.channels() as usize;
                    log::info!(
                        "Capture format: {} Hz, {} channels",
                        info.rate(),
                        info.channels()
                    );
                }
                Err(error) => capture.events.fail(error),
            }
        })
        .process(process)
        .register()
        .context("Cannot register capture callbacks")
}

fn parse_format(param: &Pod) -> Result<AudioInfoRaw> {
    let media = format_utils::parse_format(param).context("Invalid media type")?;
    ensure!(
        media == (MediaType::Audio, MediaSubtype::Raw),
        "Expected raw audio"
    );
    let mut info = AudioInfoRaw::new();
    info.parse(param).context("Invalid raw audio format")?;
    ensure!(
        info.format() == AudioFormat::F32LE && info.channels() > 0,
        "Expected interleaved F32LE audio"
    );
    Ok(info)
}

fn process(stream: &Stream, capture: &mut Capture) {
    let Some(mut buffer) = stream.dequeue_buffer() else {
        return;
    };
    let events = &capture.events;
    if capture.channels == 0 {
        return;
    }
    let Some(data) = buffer.datas_mut().first_mut() else {
        return;
    };
    let chunk = data.chunk();
    if chunk.flags().contains(ChunkFlags::CORRUPTED) {
        return;
    }
    let db = if chunk.flags().bits() as u32 & spa::sys::SPA_CHUNK_FLAG_EMPTY != 0 {
        f32::NEG_INFINITY
    } else {
        let offset = chunk.offset() as usize;
        let size = chunk.size() as usize;
        let Some(bytes) = data.data() else { return };
        let Some(samples) = valid_chunk(bytes, offset, size) else {
            return;
        };
        let Some(db) = rms_db(samples, capture.channels) else {
            return;
        };
        db
    };
    let now = Instant::now();
    events.last_frame.set(Some(now));
    events.meter.observe(db);
    events.detector.borrow_mut().observe(db, now);
}

/// SPA specifies a modulo offset within the mapped buffer. Never measure
/// capacity outside the valid contiguous chunk.
fn valid_chunk(bytes: &[u8], offset: usize, size: usize) -> Option<&[u8]> {
    let start = offset.checked_rem(bytes.len())?;
    bytes[start..].get(..size.min(bytes.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measurement_excludes_padding_and_rejects_truncated_chunks() {
        let bytes: Vec<_> = [1.0_f32, 0.25, 0.25, 1.0]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect();
        for offset in [4, bytes.len() + 4] {
            let samples = valid_chunk(&bytes, offset, 8).unwrap();
            assert!((rms_db(samples, 1).unwrap() + 12.0412).abs() < 0.001);
        }
        assert!(valid_chunk(&bytes, 12, 8).is_none());
        assert!(valid_chunk(&[], 0, 4).is_none());
    }
}
