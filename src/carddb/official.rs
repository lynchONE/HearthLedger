use super::{client, Card, CardDb, CardDbStatus};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
    time::Duration,
};

// 国服官网 https://hs.blizzard.cn/cards/ 使用的公开卡牌浏览器。
const CATALOG: &str = "https://webapi.blizzard.cn/hs-cards-api-server/api/web/cards/constructed";
#[derive(Deserialize)]
struct Page {
    list: Vec<WebsiteCard>,
    total: usize,
}
#[derive(Deserialize)]
struct Response {
    data: Page,
    code: i32,
}
#[derive(Deserialize)]
struct WebsiteCard {
    id: u32,
    name: String,
    card_set_id: u32,
    image: Option<String>,
    crop_image: Option<String>,
    multi_class_ids: Option<Vec<u32>>,
    multi_type_ids: Option<Vec<u32>>,
}
#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Artwork {
    pub dbf: u32,
    pub full: String,
    pub crop: String,
}
pub type Images = Arc<RwLock<HashMap<String, Artwork>>>;

#[derive(Serialize, Deserialize)]
struct Catalog {
    cards: Vec<Card>,
    images: HashMap<String, Artwork>,
}

fn fetch(agent: &ureq::Agent, params: serde_json::Value) -> Result<Page, String> {
    let result: Response = agent
        .post(CATALOG)
        .send_json(params)
        .map_err(|e| format!("国服卡牌浏览器连接失败 {e}"))?
        .into_json()
        .map_err(|e| format!("国服卡牌浏览器数据异常 {e}"))?;
    if result.code != 0 {
        return Err(format!("官网卡库返回 {}", result.code));
    }
    Ok(result.data)
}
pub fn child_image(agent: &ureq::Agent, id: u32, full: bool) -> Option<String> {
    let page = fetch(agent, serde_json::json!({"ids":[id]})).ok()?;
    let c = page.list.into_iter().find(|c| c.id == id)?;
    if full {
        c.image
    } else {
        c.crop_image
    }
}
fn website() -> Result<Vec<WebsiteCard>, String> {
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(15)).build();
    let mut data = vec![];
    let mut seen = HashSet::new();
    for page in 1..=100 {
        let p = fetch(
            &agent,
            serde_json::json!({"page":page,"page_size":200,"set":"wild","class":"all","sort":"manaCost:asc","attack":-1,"health":-1}),
        )?;
        if p.total < 5000 || p.list.is_empty() || p.list.iter().any(|c| !seen.insert(c.id)) {
            return Err("官网卡库分页不完整，已保留上次的卡库".into());
        }
        data.extend(p.list);
        if data.len() == p.total {
            return Ok(data);
        }
        std::thread::sleep(Duration::from_millis(180));
    }
    Err("官网数据超出预期页数".into())
}

fn combine(mut cards: Vec<Card>, web: Vec<WebsiteCard>) -> Result<Catalog, String> {
    let mut by_id: HashMap<_, _> = web.into_iter().map(|c| (c.id, c)).collect();
    let mut crops = HashMap::new();
    for c in by_id.values() {
        if let Some(url) = c.crop_image.as_ref().filter(|u| !u.is_empty()) {
            crops.insert(c.name.clone(), url.clone());
        }
    }
    let mut images = HashMap::new();
    let mut matched = 0;
    for c in &mut cards {
        let mut art = Artwork {
            dbf: c.dbf_id,
            ..Default::default()
        };
        if let Some(w) = by_id.remove(&c.dbf_id) {
            matched += 1;
            c.set = w.card_set_id.to_string();
            c.classes = w
                .multi_class_ids
                .unwrap_or_default()
                .into_iter()
                .map(client::class)
                .filter(|v| !v.is_empty())
                .map(String::from)
                .collect();
            c.races = w
                .multi_type_ids
                .unwrap_or_default()
                .into_iter()
                .map(client::race)
                .filter(|v| !v.is_empty())
                .map(String::from)
                .collect();
            art.full = w.image.unwrap_or_default();
            art.crop = w
                .crop_image
                .filter(|s| !s.is_empty())
                .or_else(|| crops.get(&c.name).cloned())
                .unwrap_or_default();
        }
        images.insert(c.id.clone(), art);
    }
    if matched < 5000 {
        return Err("客户端与官网卡牌编号匹配不足，未替换缓存".into());
    }
    Ok(Catalog { cards, images })
}

pub fn directory(configured: &str) -> Option<PathBuf> {
    crate::ui::tracker::hearthstone_process()
        .map(|v| v.0)
        .or_else(|| (!configured.trim().is_empty()).then(|| PathBuf::from(configured.trim())))
}
impl CardDb {
    fn install(&self, catalog: Catalog) {
        *self.images.write().unwrap() = catalog.images;
        self.replace_cards(catalog.cards, "炉石传说客户端 · 国服官网");
    }
    pub(super) fn load_cache(&self) -> Result<(), String> {
        let bytes = fs::read(&self.cache_path).map_err(|e| e.to_string())?;
        let data: Catalog = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        if data.cards.len() < 20000 || data.images.len() < 5000 {
            return Err("缓存不完整".into());
        }
        self.install(data);
        Ok(())
    }
    pub fn load_installed_if_empty(&self, dir: &Path) {
        let empty = self.images.read().unwrap().is_empty();
        if !empty
            && self
                .inner
                .read()
                .unwrap()
                .all
                .iter()
                .any(|card| card.rune_cost != [0; 3])
        {
            return;
        }
        let Ok(cards) = client::read(dir) else { return };
        if empty {
            self.replace_cards(cards, "炉石传说客户端 · 本机卡牌数据");
        } else {
            // 旧目录没有符文数据。仅补充本机卡表中的需求，保留原有卡图和多种族信息。
            let costs: HashMap<_, _> = cards
                .into_iter()
                .filter(|c| c.rune_cost != [0; 3])
                .map(|c| (c.id, c.rune_cost))
                .collect();
            let mut db = self.inner.write().unwrap();
            let super::InnerDb {
                by_id,
                by_id_upper,
                by_dbf,
                collectible,
                all,
                ..
            } = &mut *db;
            for card in by_id
                .values_mut()
                .chain(by_id_upper.values_mut())
                .chain(by_dbf.values_mut())
                .chain(collectible.iter_mut())
                .chain(all.iter_mut())
            {
                if let Some(cost) = costs.get(&card.id) {
                    card.rune_cost = *cost;
                }
            }
        }
    }
    pub fn needs_sync(&self, dir: &Path) -> bool {
        let Some(cache) = self.cache_path.metadata().and_then(|m| m.modified()).ok() else {
            return true;
        };
        self.images.read().unwrap().is_empty()
            || dir
                .join("Data/Win/dbf.unity3d")
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|t| t > cache)
            || cache.elapsed().is_ok_and(|age| age.as_secs() > 86400)
    }
    pub fn sync_official(&self, dir: &Path) -> Result<CardDbStatus, String> {
        let _guard = self.sync_lock.try_lock().map_err(|_| "卡库同步正在进行")?;
        let cards = client::read(dir)?;
        let catalog = combine(cards, website()?)?;
        if let Some(parent) = self.cache_path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let tmp = self.cache_path.with_extension("tmp");
        let bytes = serde_json::to_vec(&catalog).map_err(|e| e.to_string())?;
        fs::write(&tmp, bytes)
            .and_then(|_| fs::rename(&tmp, &self.cache_path))
            .map_err(|e| format!("保存官方卡库失败 {e}"))?;
        self.install(catalog);
        Ok(self.status())
    }
}
