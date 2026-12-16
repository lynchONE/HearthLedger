use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use super::official::Images;
/// 解码后的卡牌原画横条 BGRA 像素（供 Direct2D 快速创建 GPU 位图）
#[derive(Clone)]
pub struct DecodedTile {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// 轻量异步官方炉石卡牌原画缩略条缓存器（磁盘缓存 data/official/tiles + 内存按需解码，不阻塞 UI）
pub struct TileCache {
    cache_dir: PathBuf,
    images: Images,
    full: bool,
    decoded: Mutex<HashMap<String, Option<Arc<DecodedTile>>>>,
    in_flight: Mutex<HashSet<String>>,
    retry: Mutex<HashMap<String, std::time::Instant>>,
}

impl TileCache {
    pub fn new(data_dir: &Path, images: Images) -> Self {
        Self::with_source(data_dir.join("official/tiles"), images, false)
    }
    pub fn portraits(data_dir: &Path, images: Images) -> Self {
        Self::with_source(data_dir.join("official/portraits"), images, true)
    }
    fn with_source(cache_dir: PathBuf, images: Images, full: bool) -> Self {
        let _ = fs::create_dir_all(&cache_dir);
        Self {
            cache_dir,
            images,
            full,
            decoded: Mutex::new(HashMap::new()),
            in_flight: Mutex::new(HashSet::new()),
            retry: Default::default(),
        }
    }

    /// 非阻塞获取指定卡牌的官方原画缩略条；若尚未加载则异步拉取/解码并在完成后回调通知重绘
    pub fn get_or_fetch<F>(self: &Arc<Self>, card_id: &str, on_ready: F) -> Option<Arc<DecodedTile>>
    where
        F: Fn() + Send + 'static,
    {
        if card_id.is_empty() || card_id.starts_with("DBF_") {
            return None;
        }
        let Some(art) = self.images.read().unwrap().get(card_id).cloned() else {
            return None;
        };
        let key = card_id.to_string();

        if let Ok(guard) = self.decoded.lock() {
            if let Some(cached) = guard.get(&key) {
                return cached.clone();
            }
        }

        if self
            .retry
            .lock()
            .unwrap()
            .get(&key)
            .is_some_and(|time| time.elapsed() < Duration::from_secs(60))
        {
            return None;
        }
        // 先检查是否已在后台拉取，避免重复请求
        {
            let mut fl = self.in_flight.lock().unwrap();
            if !fl.insert(key.clone()) {
                return None;
            }
        }

        let cache = Arc::clone(self);
        thread::spawn(move || {
            let result = cache.load_or_download(&key, art).ok().map(Arc::new);
            if let Ok(mut guard) = cache.decoded.lock() {
                // 大图只保留最近使用的一小批，磁盘副本可直接再解码。
                if cache.full && guard.len() >= 16 {
                    guard.clear();
                }
                if result.is_some() {
                    guard.insert(key.clone(), result.clone());
                    cache.retry.lock().unwrap().remove(&key);
                } else {
                    cache
                        .retry
                        .lock()
                        .unwrap()
                        .insert(key.clone(), std::time::Instant::now());
                }
            }
            if let Ok(mut fl) = cache.in_flight.lock() {
                fl.remove(&key);
            }
            if result.is_some() {
                on_ready();
            }
        });

        None
    }

    fn load_or_download(&self, card_id: &str, art: super::official::Artwork) -> Result<DecodedTile, String> {
        let safe_name: String = card_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        if safe_name.is_empty() {
            return Err("无效卡牌 ID".to_string());
        }
        let mut url = if self.full { art.full } else { art.crop };
        let filename = url
            .rsplit('/')
            .next()
            .filter(|s| {
                s.ends_with(".png")
                    && s.len() < 120
                    && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'.')
            })
            .map(String::from)
            .unwrap_or_else(|| format!("{}.png", safe_name));
        let file_path = self.cache_dir.join(filename);

        let image_bytes = if file_path.exists() {
            fs::read(&file_path).map_err(|e| format!("读取本地卡图缓存失败: {}", e))?
        } else {
            let agent = ureq::AgentBuilder::new()
                .timeout_connect(Duration::from_secs(6))
                .timeout_read(Duration::from_secs(10))
                .user_agent("HearthLedger-Hearthstone-Assistant/0.2")
                .build();
            if url.is_empty() {
                url = super::official::child_image(&agent, art.dbf, self.full).unwrap_or_default();
            }
            if !url.starts_with("https://hs.res.netease.com/") {
                return Err("官网未提供该卡图".into());
            }
            let resp = agent
                .get(&url)
                .call()
                .map_err(|e| format!("下载卡面原画失败: {}", e))?;
            let mut bytes = Vec::new();
            std::io::Read::read_to_end(
                &mut std::io::Read::take(resp.into_reader(), 8 * 1024 * 1024),
                &mut bytes,
            )
            .map_err(|e| format!("读取卡面图像流失败: {}", e))?;
            if bytes.len() < 128 {
                return Err("卡面图像体积异常".to_string());
            }
            let decoded = decode_to_premul_bgra(&bytes)?;
            let _ = fs::write(&file_path, &bytes);
            return Ok(decoded);
        };

        decode_to_premul_bgra(&image_bytes)
    }
}

fn decode_to_premul_bgra(bytes: &[u8]) -> Result<DecodedTile, String> {
    // 部分官网缩略图的扩展名和 Content-Type 都是 PNG，实际文件为 JPEG。
    if bytes.starts_with(&[0xff, 0xd8]) {
        let mut decoder = jpeg_decoder::Decoder::new(bytes);
        decoder.set_max_decoding_buffer_size(32 * 1024 * 1024);
        let rgb = decoder.decode().map_err(|e| format!("解码卡面 JPEG 失败 {e}"))?;
        let info = decoder.info().ok_or("缺少 JPEG 图像信息")?;
        if info.pixel_format != jpeg_decoder::PixelFormat::RGB24 {
            return Err("不支持的 JPEG 色彩格式".into());
        }
        let bgra = rgb
            .chunks_exact(3)
            .flat_map(|p| [p[2], p[1], p[0], 255])
            .collect();
        return Ok(DecodedTile {
            width: info.width.into(),
            height: info.height.into(),
            bgra,
        });
    }
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|e| format!("解码卡面 PNG 头失败: {}", e))?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| format!("解码卡面 PNG 帧失败: {}", e))?;
    let src = &buf[..info.buffer_size()];

    let px_count = (info.width as usize) * (info.height as usize);
    let mut bgra = vec![0u8; px_count * 4];

    match info.color_type {
        png::ColorType::Rgba => {
            for (i, ch) in src.chunks_exact(4).take(px_count).enumerate() {
                let a = ch[3] as u16;
                bgra[i * 4] = ((ch[2] as u16 * a) / 255) as u8;
                bgra[i * 4 + 1] = ((ch[1] as u16 * a) / 255) as u8;
                bgra[i * 4 + 2] = ((ch[0] as u16 * a) / 255) as u8;
                bgra[i * 4 + 3] = ch[3];
            }
        }
        png::ColorType::Rgb => {
            for (i, ch) in src.chunks_exact(3).take(px_count).enumerate() {
                bgra[i * 4] = ch[2];
                bgra[i * 4 + 1] = ch[1];
                bgra[i * 4 + 2] = ch[0];
                bgra[i * 4 + 3] = 255;
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for (i, ch) in src.chunks_exact(2).take(px_count).enumerate() {
                let g = ((ch[0] as u16 * ch[1] as u16) / 255) as u8;
                bgra[i * 4] = g;
                bgra[i * 4 + 1] = g;
                bgra[i * 4 + 2] = g;
                bgra[i * 4 + 3] = ch[1];
            }
        }
        png::ColorType::Grayscale => {
            for (i, &g) in src.iter().take(px_count).enumerate() {
                bgra[i * 4] = g;
                bgra[i * 4 + 1] = g;
                bgra[i * 4 + 2] = g;
                bgra[i * 4 + 3] = 255;
            }
        }
        _ => return Err("不支持的 PNG 色彩格式".to_string()),
    }

    Ok(DecodedTile {
        width: info.width,
        height: info.height,
        bgra,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "需要已同步的官方卡库和网络"]
    fn verify_official_images() {
        let dir = Path::new("target/release/data");
        let db = crate::carddb::CardDb::new(dir);
        let tmp = std::env::temp_dir().join(format!("bt-tiles-{}", std::process::id()));
        for full in [false, true] {
            let cache = TileCache::with_source(tmp.clone(), db.images.clone(), full);
            for id in ["CORE_CS2_179", "CORE_EX1_028"] {
                let art = db.images.read().unwrap()[id].clone();
                let t = cache.load_or_download(id, art).unwrap();
                println!("{} full={} {}x{}", id, full, t.width, t.height);
                assert!(t.width > 64 && t.height > 32);
            }
        }
        fs::remove_dir_all(tmp).unwrap();
    }
}
