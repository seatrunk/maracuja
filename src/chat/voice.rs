// Only the public language pack is downloaded. Audio recognition runs in a browser worker.
use super::*;
use axum::body::Bytes;
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use tokio::sync::OnceCell;

const URL: &str = "https://raw.githubusercontent.com/dkaraush/tinyasr/388ffb2eb7d3ba39d9c6b39272f2d6a47b1dc454/models/en-es-it-pt.tzf.gz";
const HASH: &str = "7f2dcfcf16abd076769291aff538afa48ae08697c1ec69b90c7b9896f28b2e20";
const SIZE: usize = 32201841;
const UNAVAILABLE: Error = Error(503, "Transcrição indisponível. Você pode enviar o áudio.");
static PACK: OnceCell<Bytes> = OnceCell::const_new();

fn valid(b: &[u8]) -> bool {
    b.len() == SIZE && format!("{:x}", Sha256::digest(b)) == HASH
}

async fn load(dir: PathBuf) -> Result<Bytes> {
    let path = dir.join(format!("voice-{HASH}.tzf.gz"));
    let cached = path.clone();
    if let Some(bytes) = tokio::task::spawn_blocking(move || {
        if cached.symlink_metadata().ok()?.len() != SIZE as u64 {
            return None;
        }
        let data = std::fs::read(cached).ok()?;
        valid(&data).then_some(data)
    })
    .await
    .map_err(|_| UNAVAILABLE)?
    {
        return Ok(bytes.into());
    }
    let url = net::validate_url(URL, true)
        .await
        .map_err(|_| UNAVAILABLE)?;
    let mut response = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(90))
        .build()
        .map_err(|_| UNAVAILABLE)?
        .get(url)
        .send()
        .await
        .map_err(|_| UNAVAILABLE)?;
    if !response.status().is_success() {
        return Err(UNAVAILABLE);
    }
    let mut data = Vec::with_capacity(SIZE);
    while let Some(chunk) = response.chunk().await.map_err(|_| UNAVAILABLE)? {
        if data.len() + chunk.len() > SIZE {
            return Err(UNAVAILABLE);
        }
        data.extend_from_slice(&chunk);
    }
    tokio::task::spawn_blocking(move || {
        if !valid(&data) {
            return Err(UNAVAILABLE);
        }
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, &data).is_ok() {
            let _ = std::fs::rename(tmp, path);
        }
        Ok(Bytes::from(data))
    })
    .await
    .map_err(|_| UNAVAILABLE)?
}

pub async fn model(State(app): State<App>, h: HeaderMap) -> Result<Response> {
    app.sql(move |db| writer(db, &h).map(|_| ())).await?;
    let bytes = PACK.get_or_try_init(|| load(app.data_dir)).await?;
    Ok(([(header::CONTENT_TYPE, "application/gzip")], bytes.clone()).into_response())
}
