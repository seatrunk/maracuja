use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::io::Cursor;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Upload {
    kind: String,
    data: String,
}

pub struct File {
    pub mime: &'static str,
    pub data: Vec<u8>,
}

const MAX_IMAGE: usize = 2800000;
const SIDE: u32 = 1600;
const RATE: u32 = 16000;

pub fn prepare(upload: Upload) -> Result<(Value, File)> {
    let data = STANDARD.decode(upload.data).map_err(|_| invalid())?;
    match upload.kind.as_str() {
        "image" if data.len() <= MAX_IMAGE => {
            image(&data).ok_or(Error(400, "Imagem inválida ou muito grande."))
        }
        "audio"
            if (3200..=RATE as usize * 2 * 60).contains(&data.len())
                && data.len().is_multiple_of(2) =>
        {
            let millis = data.len() as u32 * 1000 / (2 * RATE);
            Ok((
                json!({"kind":"audio","ms":millis}),
                File {
                    mime: "audio/wav",
                    data: wave(&data),
                },
            ))
        }
        _ => Err(Error(400, "Confira o tipo e o tamanho do anexo.")),
    }
}

// The browser normalizes raster formats. Decode and encode a single bounded frame
// here as well, so metadata, extra chunks and trailing bytes are never served.
fn image(data: &[u8]) -> Option<(Value, File)> {
    let mut decoder = png::Decoder::new(Cursor::new(data));
    decoder.set_limits(png::Limits {
        bytes: 16 * 1024 * 1024,
    });
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    let mut reader = decoder.read_info().ok()?;
    let info = reader.info();
    let (w, h) = (info.width, info.height);
    if w > SIDE
        || h > SIDE
        || info.interlaced
        || info.animation_control.is_some()
        || info.bit_depth != png::BitDepth::Eight
        || !matches!(info.color_type, png::ColorType::Rgb | png::ColorType::Rgba)
    {
        return None;
    }
    let mut pixels = vec![0; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut pixels).ok()?;
    reader.finish().ok()?;
    let mut output = vec![];
    let mut encoder = png::Encoder::new(&mut output, w, h);
    encoder.set_color(frame.color_type);
    encoder.set_depth(frame.bit_depth);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().ok()?;
    writer
        .write_image_data(&pixels[..frame.buffer_size()])
        .ok()?;
    writer.finish().ok()?;
    if output.len() > 4 * 1024 * 1024 {
        return None;
    }
    Some((
        json!({"kind":"image","width":w,"height":h}),
        File {
            mime: "image/png",
            data: output,
        },
    ))
}

// Build the header ourselves. The upload is just signed little-endian 16 kHz mono samples.
fn wave(pcm: &[u8]) -> Vec<u8> {
    let size = pcm.len() as u32;
    let mut wav = Vec::with_capacity(pcm.len() + 44);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(size + 36).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    wav.extend_from_slice(&RATE.to_le_bytes());
    wav.extend_from_slice(&(RATE * 2).to_le_bytes());
    wav.extend_from_slice(b"\x02\0\x10\0data");
    wav.extend_from_slice(&size.to_le_bytes());
    wav.extend_from_slice(pcm);
    wav
}

pub async fn read(
    State(app): State<App>,
    h: HeaderMap,
    axum::extract::Path((pid, id)): axum::extract::Path<(i64, i64)>,
) -> Result<Response> {
    let hdr = h.clone();
    let (mime, bytes) = app
        .sql(move |db| {
            auth::scoped(db, &hdr, pid)?;
            channels::destination(db, pid, None, Some(id))?;
            db.query_row(
                "SELECT mime,data FROM chat_media WHERE message=?",
                [id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?)),
            )
            .optional()?
            .ok_or(Error(404, "Anexo indisponível."))
        })
        .await?;
    let total = bytes.len();
    let mut status = StatusCode::OK;
    let mut content = axum::body::Bytes::from(bytes);
    let mut headers = HeaderMap::new();
    if mime == "audio/wav" {
        headers.insert(header::ACCEPT_RANGES, "bytes".parse().unwrap());
        if let Some(raw) = h.get(header::RANGE).and_then(|v| v.to_str().ok()) {
            let Some((from, to)) = range(raw, total) else {
                return Ok((
                    StatusCode::RANGE_NOT_SATISFIABLE,
                    [(header::CONTENT_RANGE, format!("bytes */{total}"))],
                )
                    .into_response());
            };
            status = StatusCode::PARTIAL_CONTENT;
            headers.insert(
                header::CONTENT_RANGE,
                format!("bytes {from}-{to}/{total}").parse().unwrap(),
            );
            content = content.slice(from..=to);
        }
    }
    headers.insert(header::CONTENT_TYPE, mime.parse().map_err(|_| invalid())?);
    Ok((status, headers, content).into_response())
}
fn range(s: &str, n: usize) -> Option<(usize, usize)> {
    let (a, b) = s.strip_prefix("bytes=")?.split_once('-')?;
    let last = n.checked_sub(1)?;
    let start = if a.is_empty() {
        n.saturating_sub(b.parse().ok()?)
    } else {
        a.parse().ok()?
    };
    let end = if b.is_empty() || a.is_empty() {
        last
    } else {
        b.parse::<usize>().ok()?.min(last)
    };
    (start <= end).then_some((start, end))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wav_header_and_seeking() {
        let wav = wave(&[0; 32000]);
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(&wav[36..40], b"data");
        assert_eq!(wav.len(), 32044);
        assert_eq!(range("bytes=0-1", 32044), Some((0, 1)));
        assert_eq!(range("bytes=44-", 32044), Some((44, 32043)));
        assert_eq!(range("bytes=-12", 32044), Some((32032, 32043)));
        for bad in [
            "bytes=8-5",
            "bytes=32044-",
            "bytes=0-1,4-8",
            "abc",
            "bytes=-0",
        ] {
            assert_eq!(range(bad, 32044), None);
        }
    }
}
