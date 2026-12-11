//! The game's vehicle catalog: every vehicle model, with the name and make the game shows for it,
//! and a search over them (what a vehicle picker needs).

use alloc::string::String;
use alloc::vec::Vec;

use zrox_rt::engine;

use crate::pinyin;
use crate::{Game, Model, Weapon};

/// A weapon the game defines, with the name it shows and its group (e.g. "Pistol").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeaponModel {
    pub weapon: Weapon,
    /// The name the game shows; empty if the game has no text for it.
    pub name: String,
    /// The weapon group, e.g. "Rifle"; empty for groups without a known name.
    pub group: String,
    /// The group's place in the weapon wheel (lower first).
    order: usize,
}

impl WeaponModel {
    /// The name, or the weapon hash when the game has no name for it.
    pub fn label(&self) -> String {
        if self.name.is_empty() {
            alloc::format!("{:#010x}", self.weapon.hash())
        } else {
            self.name.clone()
        }
    }
}

/// A vehicle model the game defines, with its display name and make in the player's language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VehicleModel {
    pub model: Model,
    /// The name the game shows (e.g. "Banshee"). Empty for the few models the game has no name for.
    pub name: String,
    /// The manufacturer (e.g. "Bravado"); empty if the game has none (trains, trailers, ...).
    pub make: String,
}

impl VehicleModel {
    /// "Make Name", or whichever of the two exists, or the model hash.
    pub fn label(&self) -> String {
        match (self.make.is_empty(), self.name.is_empty()) {
            (false, false) => alloc::format!("{} {}", self.make, self.name),
            (true, false) => self.name.clone(),
            (false, true) => alloc::format!("{} ({:#018x})", self.make, self.model.hash()),
            (true, true) => alloc::format!("{:#018x}", self.model.hash()),
        }
    }
}

impl Game<'_> {
    /// Every vehicle model the game defines, loaded or not, sorted by make and name. Models that
    /// aren't streamed in can still be spawned with [`Game::spawn_vehicle_cheat`].
    pub fn vehicle_models(&self) -> Vec<VehicleModel> {
        let mut list: Vec<VehicleModel> = engine::vehicle_models()
            .into_iter()
            .map(|e| VehicleModel {
                model: Model::from_hash(e.hash),
                name: engine::text(e.name_label).unwrap_or_default(),
                make: engine::text(e.make_label).unwrap_or_default(),
            })
            .collect();
        sort(&mut list);
        list
    }

    /// The vehicle models matching `query` (see [`search`]), best match first.
    pub fn find_vehicle_models(&self, query: &str) -> Vec<VehicleModel> {
        search(&self.vehicle_models(), query).into_iter().cloned().collect()
    }
}

impl Game<'_> {
    /// Every weapon the game defines as an item (so it can be given), with its name and group,
    /// sorted the way the weapon wheel groups them, then by name.
    pub fn weapons(&self) -> Vec<WeaponModel> {
        use zrox_rt::layout::game::WEAPON_GROUPS;
        let mut list: Vec<WeaponModel> = engine::weapon_items()
            .into_iter()
            .map(|e| {
                let (order, group) = WEAPON_GROUPS
                    .iter()
                    .position(|&(h, _)| h == e.group)
                    .map_or((WEAPON_GROUPS.len(), ""), |i| (i, WEAPON_GROUPS[i].1));
                WeaponModel {
                    weapon: Weapon::from_hash(e.hash),
                    name: engine::text(e.name_label).unwrap_or_default(),
                    group: group.into(),
                    order,
                }
            })
            .collect();
        list.sort_by(|a, b| (a.order, a.name.is_empty(), a.name.to_lowercase()).cmp(&(b.order, b.name.is_empty(), b.name.to_lowercase())));
        list
    }
}

fn sort(list: &mut [VehicleModel]) {
    list.sort_by(|a, b| {
        let key = |v: &VehicleModel| (v.name.is_empty(), v.make.to_lowercase(), v.name.to_lowercase(), v.model);
        key(a).cmp(&key(b))
    });
}

/// High-level vehicle category for browsing the vehicle spawner menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum VehicleCategory {
    Sports,
    Muscle,
    Sedan,
    SuvOffroad,
    Motorcycle,
    Aircraft,
    Boat,
    EmergencyMilitary,
    Commercial,
    Other,
}

impl VehicleCategory {
    /// All categories in menu display order.
    pub const ALL: [VehicleCategory; 10] = [
        VehicleCategory::Sports,
        VehicleCategory::Muscle,
        VehicleCategory::Sedan,
        VehicleCategory::SuvOffroad,
        VehicleCategory::Motorcycle,
        VehicleCategory::Aircraft,
        VehicleCategory::Boat,
        VehicleCategory::EmergencyMilitary,
        VehicleCategory::Commercial,
        VehicleCategory::Other,
    ];

    /// Simplified Chinese display name for UI menus.
    pub const fn label(self) -> &'static str {
        match self {
            VehicleCategory::Sports => "跑车与超跑",
            VehicleCategory::Muscle => "肌肉与经典车",
            VehicleCategory::Sedan => "轿车与紧凑型",
            VehicleCategory::SuvOffroad => "SUV 与越野皮卡",
            VehicleCategory::Motorcycle => "摩托与自行车",
            VehicleCategory::Aircraft => "飞机与直升机",
            VehicleCategory::Boat => "船只与水上载具",
            VehicleCategory::EmergencyMilitary => "警用与军用特种",
            VehicleCategory::Commercial => "商用与工业载具",
            VehicleCategory::Other => "其他载具",
        }
    }
}

fn has_any(text: &str, patterns: &[&str]) -> bool {
    patterns.iter().any(|&p| text.contains(p))
}

/// Classifies a vehicle into a [`VehicleCategory`] using both Simplified Chinese and English
/// model/make keywords (without requiring an unverified native class getter).
pub fn classify_vehicle(v: &VehicleModel) -> VehicleCategory {
    let name = v.name.to_lowercase();
    let make = v.make.to_lowercase();
    let combined = alloc::format!("{make} {name}");

    // 1. Emergency & military first so armed/police variants don't fall into cars/aircraft.
    if has_any(
        &combined,
        &[
            "警车", "警用", "巡逻", "消防", "救护", "特警", "国安", "联邦", "防暴", "坦克", "装甲",
            "运兵", "押运", "囚车", "犀牛", "义警", "武装", "九头蛇", "野人", "女武神", "猎手", "阿库拉",
            "police", "sheriff", "pranger", "fib", "firetruk", "ambulance", "riot", "rhino",
            "barracks", "crusader", "insurgent", "apc", "khanjali", "scarab", "halftrack",
            "menacer", "swat", "noose", "lguard", "lifeguard", "park ranger", "vigilante",
        ],
    ) {
        return VehicleCategory::EmergencyMilitary;
    }

    // 2. Aircraft & helicopters.
    if has_any(
        &combined,
        &[
            "直升机", "飞机", "客机", "喷气", "滑翔", "飞艇", "运输机", "小蛮牛", "秃鹰", "雀",
            "野鸭", "天煞", "莫洛托克", "派罗", "恶棍", "霍华德", "穿梭者", "斯威夫特", "浩劫",
            "沃拉托", "阿尔科诺斯特", "heli", "plane", "maverick", "frogger", "buzzard", "savage",
            "valkyrie", "akula", "sparrow", "seasparrow", "swift", "supervolito", "volatus",
            "havok", "annihilator", "cargobob", "titan", "luxor", "shamal", "vestra", "velum",
            "dodo", "mammatus", "cuban", "besra", "lazer", "hydra", "molotok", "pyro", "rogue",
            "seabreeze", "starling", "nokota", "ultralight", "blimp", "avenger", "mogul", "tula",
            "buckingham", "白金汉", "joebuilt", "skylift", "nimbus", "miljet",
        ],
    ) {
        return VehicleCategory::Aircraft;
    }

    // 3. Boats, submersibles, watercraft.
    if has_any(
        &combined,
        &[
            "潜艇", "小艇", "摩托艇", "帆船", "游艇", "气垫船", "皮划", "渔船", "虎鲸", "阿维萨",
            "水陆", "喷气max", "boat", "yacht", "speedophile", "kraken", "dinghy", "jetmax",
            "marquis", "seashark", "speeder", "squalo", "submersible", "suntrap", "toro",
            "tropic", "longfin", "kurtz", "kosatka", "avisa", "tug",
        ],
    ) {
        return VehicleCategory::Boat;
    }

    // 4. Motorcycles & bicycles.
    if has_any(
        &combined,
        &[
            "摩托", "机车", "自行车", "单车", "山地车", "死飞", "巴提", "白鸟", "双t", "桑切斯",
            "曼切兹", "圣太郎", "暴君", "夜刃", "奇美拉", "石像鬼", "鞭笞者", "街头恶魔",
            "sfb", "bati", "akuma", "hakuchou", "double-t", "double t", "shinobi", "reever",
            "sanchez", "manchez", "bf400", "ruffian", "vader", "pcj", "faggio", "bagger",
            "daemon", "hexer", "innovation", "zombie", "nightblade", "avarus", "chimera",
            "gargoyle", "ratbike", "sanctus", "wolfsbane", "sovereign", "shotaro", "oppressor",
            "vortex", "esskey", "diabolus", "lectro", "thrust", "vindicator", "bmx", "cruiser",
            "scorcher", "tri-cycles", "whippet", "endurex", "inductor", "powersurge", "acid",
            "lcc", "principe", "普林西比", "western motorcycle", "shitzu", "诗津",
        ],
    ) {
        return VehicleCategory::Motorcycle;
    }

    // 5. Commercial, utility, service, heavy & rail vehicles.
    if has_any(
        &combined,
        &[
            "火车", "列车", "电车", "拖车", "挂车", "卡车", "货车", "厢式", "巴士", "客车",
            "公交", "出租", "计程", "垃圾", "工程", "叉车", "推土", "挖掘", "吊车", "起重",
            "拖拉机", "割草", "扫地", "清障", "半挂", "搅拌", "翻斗", "油罐", "骡子", "跑德",
            "乔氏", "毛里", "train", "trailer", "bus", "coach", "taxi", "cab", "mule",
            "benson", "pounder", "phantom", "hauler", "packer", "brickade", "stockade",
            "trash", "bulldozer", "cutter", "dump", "handler", "mixer", "tiptruck", "rubble",
            "biff", "flatbed", "towtruck", "tractor", "mower", "caddy", "airtug", "docktug",
            "ripley", "forklift", "utillitruck", "boxville", "pony", "burrito", "rumpo",
            "speedo", "youga", "journey", "camper", "mtl", "hvy", "brute", "jobuilt", "maibatsu",
        ],
    ) {
        return VehicleCategory::Commercial;
    }

    // 6. SUVs, off-roaders & pickups.
    if has_any(
        &combined,
        &[
            "suv", "越野", "皮卡", "四驱", "行者", "迪布察", "岩魔", "野牛", "沙丘", "霸王",
            "卡拉卡拉", "卡马乔", "格兰杰", "爱国者", "叛乱", "卡尼斯", "猛犸",
            "baller", "cavalcade", "dubsta", "granger", "gresley", "habanero", "huntley",
            "landstalker", "mesa", "patriot", "rocoto", "seminole", "serrano", "xls", "toros",
            "rebla", "novak", "astron", "jubilee", "iwagen", "aleutian", "castigator", "dorado",
            "vivanite", "bison", "bobcat", "bodhi", "caracara", "contender", "dune", "everon",
            "freecrawler", "guardian", "hellion", "kamacho", "ratel", "rebel", "riata",
            "sandking", "trophy", "yosemite", "walton", "terminus", "draugur", "monstrociti",
            "boor", "rancher", "canis", "mammoth",
        ],
    ) {
        return VehicleCategory::SuvOffroad;
    }

    // 7. Muscle & classics.
    if has_any(
        &combined,
        &[
            "肌肉", "复古", "老爷", "经典", "霸者", "公路霸者", "铁腕", "剑齿虎", "刀片",
            "公爵", "派系", "绝致", "英庞提", "威皮",
            "dominator", "gauntlet", "sabre", "ruiner", "phoenix", "dukes", "vigero",
            "buccaneer", "blade", "chino", "blackfin", "faction", "hotknife", "lurcher",
            "moonbeam", "nightshade", "picador", "rat-loader", "rat-truck", "slamvan",
            "stallion", "tampa", "virgo", "voodoo", "ellie", "clique", "deviant", "tulip",
            "vamos", "impaler", "hermes", "peyote", "manana", "tornado", "hustler",
            "broadway", "eudora", "greenwood", "tahoma", "buffalo", "declasse", "imponte",
            "vapid", "schyster", "bravado", "冒顿", "冒险家",
        ],
    ) {
        return VehicleCategory::Muscle;
    }

    // 8. Sports & supercars.
    if has_any(
        &combined,
        &[
            "超跑", "跑车", "赛车", "女妖", "灵蛇", "桑托劳", "奥西里斯", "瓦格纳", "克里格",
            "艾梅鲁斯", "伊格纳斯", "杰斯特", "挽歌", "王者", "彗星", "炭魔", "猎豹", "远途",
            "义大利", "古罗帝", "佩嘉西", "傲弗拉", "特卢菲", "培罗", "菲斯特", "浪子",
            "奥北", "山猫", "贝菲特", "兰帕达缇", "旋风", "爱尼仕", "尼欧", "gts", "rsx", "str",
            "banshee", "carbonizzare", "comet", "elegy", "jester", "sultan", "feltzer",
            "massacro", "furore", "lynx", "pariah", "itali", "coquette", "schlagen", "jugular",
            "v-str", "kuruma", "calico", "vectre", "cypher", "growler", "rt3000", "zr350",
            "euros", "corsita", "10f", "300r", "panthere", "stinger", "niobe", "pipistrello",
            "adder", "zentorno", "osiris", "turismo", "cheetah", "infernus", "entity", "re7b",
            "tyrus", "vagner", "xa-21", "krieger", "emerus", "grotti", "pegassi", "overflod",
            "truffade", "progen", "pfister", "dewbauchee", "obey", "ocelot", "benefactor",
            "lampadati", "hijak", "coil", "annis",
        ],
    ) {
        return VehicleCategory::Sports;
    }

    // 9. Sedans, coupes & compacts.
    if has_any(
        &combined,
        &[
            "轿车", "紧凑", "旅行", "敞篷", "豪华", "房车", "查沃斯", "华盛顿", "皇帝", "君主",
            "甲壳虫", "先驱", "沙夫特", "亚班尼", "埃努斯", "绝品", "卡林", "丁卡", "福狮",
            "karin", "dinka", "ubermacht", "vulcar", "weeny", "issi", "blista", "brioso",
            "club", "kanjo", "asbo", "panto", "prairie", "rhapsody", "asea", "asterope",
            "cognoscenti", "emperor", "fugitive", "glendale", "ingot", "intruder", "premier",
            "primo", "regina", "romero", "schafter", "stanier", "stratum", "stretch",
            "super diamond", "surge", "tailgater", "warrener", "washington", "oracle",
            "jackal", "felon", "zion", "sentinel", "exemplar", "windsor", "chavos",
            "rhinehart", "cinquemila", "deity", "envisage", "albany", "enus", "cheval",
            "dundreary", "zirconium", "bollokan",
        ],
    ) {
        return VehicleCategory::Sedan;
    }

    VehicleCategory::Other
}

/// Groups vehicles by [`VehicleCategory`] in [`VehicleCategory::ALL`] order (skipping empty buckets).
pub fn group_by_category<'a>(list: &'a [VehicleModel]) -> Vec<(VehicleCategory, Vec<&'a VehicleModel>)> {
    VehicleCategory::ALL
        .into_iter()
        .filter_map(|cat| {
            let items: Vec<&'a VehicleModel> = list.iter().filter(|v| classify_vehicle(v) == cat).collect();
            (!items.is_empty()).then_some((cat, items))
        })
        .collect()
}

/// Groups vehicles by manufacturer name (`make`), sorting brands by Pinyin/name and placing
/// vehicles with an empty `make` at the end under `"无品牌 / 其他"`.
pub fn group_by_make<'a>(list: &'a [VehicleModel]) -> Vec<(String, Vec<&'a VehicleModel>)> {
    let mut keys: Vec<(String, bool, String, String)> = Vec::new();
    for v in list {
        let empty = v.make.trim().is_empty();
        let raw_make = if empty {
            String::from("无品牌 / 其他")
        } else {
            v.make.clone()
        };
        if !keys.iter().any(|(m, _, _, _)| *m == raw_make) {
            keys.push((
                raw_make.clone(),
                empty,
                pinyin::full_compact(&raw_make),
                raw_make.to_lowercase(),
            ));
        }
    }
    keys.sort_by(|a, b| (a.1, &a.2, &a.3).cmp(&(b.1, &b.2, &b.3)));
    keys.into_iter()
        .map(|(make, empty, _, _)| {
            let items: Vec<&'a VehicleModel> = list
                .iter()
                .filter(|v| {
                    if empty {
                        v.make.trim().is_empty()
                    } else {
                        v.make == make
                    }
                })
                .collect();
            (make, items)
        })
        .collect()
}

fn compact_alnum(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !ch.is_ascii() && !ch.is_whitespace() {
            out.push(ch);
        }
    }
    out
}

/// Matches any text (such as a vehicle brand/make) by direct substring, full Pinyin, or Pinyin initials.
/// Lower returned score means a better match; `None` means no match.
pub fn search_text(haystack: &str, query: &str) -> Option<u8> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Some(0);
    }
    let words: Vec<&str> = q.split_whitespace().collect();
    let q_compact = compact_alnum(&q);

    let lower = haystack.to_lowercase();
    let py = pinyin::full_compact(haystack);
    let py_u = pinyin::full_compact_u(haystack);
    let py_spaced = pinyin::full_spaced(haystack, false);
    let py_spaced_u = pinyin::full_spaced(haystack, true);
    let abbr = pinyin::initials(haystack);

    if lower == q {
        Some(0)
    } else if !q_compact.is_empty() && (py == q_compact || py_u == q_compact || abbr == q_compact) {
        Some(1)
    } else if lower.starts_with(&q) {
        Some(2)
    } else if !q_compact.is_empty()
        && (py.starts_with(&q_compact) || py_u.starts_with(&q_compact) || abbr.starts_with(&q_compact))
    {
        Some(3)
    } else if words.iter().all(|w| {
        if lower.contains(w) {
            return true;
        }
        let wa = compact_alnum(w);
        !wa.is_empty()
            && (py.contains(&wa)
                || py_u.contains(&wa)
                || py_spaced.contains(&wa)
                || py_spaced_u.contains(&wa)
                || abbr.contains(&wa))
    }) {
        Some(4)
    } else {
        None
    }
}

/// Searches `list` for `query`, case-insensitively, supporting Chinese text, Pinyin initials,
/// full Pinyin, English names/makes, and hex model hashes, best match first:
/// 0. exact name match (`banshee`, `查沃斯XS`);
/// 1. exact Pinyin full/initials of name or make (`ybn`, `yabanni`, `cwsxs`);
/// 2. name or `"make name"` label starts with `query`;
/// 3. full Pinyin or Pinyin initials of name, make, or label starts with `query`;
/// 4. every word of `query` matches text, full Pinyin, or Pinyin initials;
/// 5. `query` is a prefix of the model hash in hex (`4892be`, `0x4892be`).
///
/// An empty query matches everything, in the list's order.
pub fn search<'a>(list: &'a [VehicleModel], query: &str) -> Vec<&'a VehicleModel> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return list.iter().collect();
    }
    let words: Vec<&str> = q.split_whitespace().collect();
    let q_compact = compact_alnum(&q);
    let hex = q.strip_prefix("0x").unwrap_or(&q);

    let mut ranked: Vec<(u8, &VehicleModel)> = list
        .iter()
        .filter_map(|v| {
            let name = v.name.to_lowercase();
            let make = v.make.to_lowercase();
            let label_str = v.label();
            let label = label_str.to_lowercase();

            let name_py = pinyin::full_compact(&v.name);
            let name_py_u = pinyin::full_compact_u(&v.name);
            let name_abbr = pinyin::initials(&v.name);

            let make_py = pinyin::full_compact(&v.make);
            let make_py_u = pinyin::full_compact_u(&v.make);
            let make_abbr = pinyin::initials(&v.make);

            let label_py = pinyin::full_compact(&label_str);
            let label_py_u = pinyin::full_compact_u(&label_str);
            let label_spaced = pinyin::full_spaced(&label_str, false);
            let label_spaced_u = pinyin::full_spaced(&label_str, true);
            let label_abbr = pinyin::initials(&label_str);

            let rank = if name == q {
                0
            } else if !q_compact.is_empty()
                && (name_py == q_compact
                    || name_py_u == q_compact
                    || name_abbr == q_compact
                    || make_py == q_compact
                    || make_py_u == q_compact
                    || make_abbr == q_compact)
            {
                1
            } else if name.starts_with(&q) || label.starts_with(&q) {
                2
            } else if !q_compact.is_empty()
                && (name_py.starts_with(&q_compact)
                    || name_py_u.starts_with(&q_compact)
                    || name_abbr.starts_with(&q_compact)
                    || make.starts_with(&q)
                    || make_py.starts_with(&q_compact)
                    || make_py_u.starts_with(&q_compact)
                    || make_abbr.starts_with(&q_compact)
                    || label_py.starts_with(&q_compact)
                    || label_py_u.starts_with(&q_compact)
                    || label_abbr.starts_with(&q_compact))
            {
                3
            } else if words.iter().all(|w| {
                if label.contains(w) {
                    return true;
                }
                let wa = compact_alnum(w);
                !wa.is_empty()
                    && (label_py.contains(&wa)
                        || label_py_u.contains(&wa)
                        || label_spaced.contains(&wa)
                        || label_spaced_u.contains(&wa)
                        || label_abbr.contains(&wa))
            }) {
                4
            } else if hex.len() >= 4 && alloc::format!("{:016x}", v.model.hash()).starts_with(hex) {
                5
            } else {
                return None;
            };
            Some((rank, v))
        })
        .collect();
    // Stable: equal ranks keep the list's order.
    ranked.sort_by_key(|&(rank, _)| rank);
    ranked.into_iter().map(|(_, v)| v).collect()
}

/// Searches weapon models for `query`, case-insensitively, best match first:
/// 1. the weapon name equals the query;
/// 2. the name or group starts with the query;
/// 3. every word of the query appears in the name or group;
/// 4. the query is a prefix of the weapon hash in hex.
///
/// An empty query matches everything, in the list's order.
pub fn search_weapons<'a>(list: &'a [WeaponModel], query: &str) -> Vec<&'a WeaponModel> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return list.iter().collect();
    }
    let words: Vec<&str> = q.split_whitespace().collect();
    let hex = q.strip_prefix("0x").unwrap_or(&q);
    let mut ranked: Vec<(u8, &WeaponModel)> = list
        .iter()
        .filter_map(|w| {
            let name = w.name.to_lowercase();
            let group = w.group.to_lowercase();
            let combined = alloc::format!("{name} {group}");
            let rank = if name == q {
                0
            } else if name.starts_with(&q) || group.starts_with(&q) {
                1
            } else if words.iter().all(|word| combined.contains(word)) {
                2
            } else if hex.len() >= 4 && alloc::format!("{:08x}", w.weapon.hash()).starts_with(hex) {
                3
            } else {
                return None;
            };
            Some((rank, w))
        })
        .collect();
    ranked.sort_by_key(|&(rank, _)| rank);
    ranked.into_iter().map(|(_, w)| w).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(hash: u64, make: &str, name: &str) -> VehicleModel {
        VehicleModel {
            model: Model::from_hash(hash),
            name: name.into(),
            make: make.into(),
        }
    }

    fn catalog() -> Vec<VehicleModel> {
        let mut list = alloc::vec![
            v(0x4892_be1f_9e76_de37, "Bravado", "Banshee"),
            v(0x6034_e585_c058_fd02, "Bravado", "'95 Bison 900"),
            v(0xab50_f481_7420_4e80, "Grotti", "Carbonizzare"),
            v(0x0af5_430c_4343_839e, "Blade", "500"),
            v(0x36d5_b35f_2db4_decf, "", "Freight Train"),
            v(0x1111_2222_3333_4444, "", ""),
            v(0x27169b29eb40b641, "Hauners", "Cargobob"),
        ];
        sort(&mut list);
        list
    }

    fn names(r: &[&VehicleModel]) -> Vec<String> {
        r.iter().map(|v| v.label()).collect()
    }

    #[test]
    fn sorted_by_make_then_name_unnamed_last() {
        let c = catalog();
        assert_eq!(c.first().unwrap().name, "Freight Train", "no make sorts first");
        assert_eq!(c.last().unwrap().label(), "0x1111222233334444", "no name sorts last");
    }

    #[test]
    fn exact_then_prefix_then_words_then_hash() {
        let c = catalog();
        assert_eq!(names(&search(&c, "banshee")), ["Bravado Banshee"]);
        assert_eq!(names(&search(&c, "  CAR ")), ["Grotti Carbonizzare", "Hauners Cargobob"]);
        assert_eq!(
            names(&search(&c, "bravado b")),
            ["Bravado Banshee", "Bravado '95 Bison 900"],
            "a prefix of the label beats words found in it"
        );
        assert_eq!(names(&search(&c, "900 bison")), ["Bravado '95 Bison 900"]);
        assert_eq!(names(&search(&c, "0x4892be")), ["Bravado Banshee"]);
        assert!(search(&c, "48").is_empty(), "short hex prefixes don't match everything");
        assert!(search(&c, "lamborghini").is_empty());
    }

    #[test]
    fn exact_name_beats_prefix() {
        let c = alloc::vec![v(1, "Bravado", "Buffalo STX"), v(2, "Bravado", "Buffalo")];
        assert_eq!(names(&search(&c, "buffalo")), ["Bravado Buffalo", "Bravado Buffalo STX"]);
    }

    #[test]
    fn empty_query_lists_all() {
        assert_eq!(search(&catalog(), " ").len(), catalog().len());
    }

    #[test]
    fn chinese_pinyin_initials_and_full_search() {
        let list = alloc::vec![
            v(0x1001, "亚班尼", "V-STR"),
            v(0x1002, "古罗帝", "义大利RSX"),
            v(0x1003, "麦霸子", "查沃斯XS"),
            v(0x1004, "威皮", "公路霸者ASP"),
            v(0x1005, "海游", "潜艇"),
            v(0x1006, "悠游", "行者ST-D"),
        ];
        assert_eq!(names(&search(&list, "ybn")), ["亚班尼 V-STR"]);
        assert_eq!(names(&search(&list, "yabanni")), ["亚班尼 V-STR"]);
        assert_eq!(names(&search(&list, "gld")), ["古罗帝 义大利RSX"]);
        assert_eq!(names(&search(&list, "guluodi")), ["古罗帝 义大利RSX"]);
        assert_eq!(names(&search(&list, "cws")), ["麦霸子 查沃斯XS"]);
        assert_eq!(names(&search(&list, "cwsxs")), ["麦霸子 查沃斯XS"]);
        assert_eq!(names(&search(&list, "chawosi")), ["麦霸子 查沃斯XS"]);
        assert_eq!(names(&search(&list, "glbz")), ["威皮 公路霸者ASP"]);
        assert_eq!(names(&search(&list, "glbz asp")), ["威皮 公路霸者ASP"]);
        assert_eq!(names(&search(&list, "gonglubazhe")), ["威皮 公路霸者ASP"]);
        assert_eq!(names(&search(&list, "qt")), ["海游 潜艇"]);
        assert_eq!(names(&search(&list, "qianting")), ["海游 潜艇"]);
        assert_eq!(names(&search(&list, "xz")), ["悠游 行者ST-D"]);
        assert_eq!(names(&search(&list, "xingzhe")), ["悠游 行者ST-D"]);
        assert!(search_text("亚班尼", "ybn").is_some());
        assert!(search_text("亚班尼", "yabanni").is_some());
    }

    #[test]
    fn vehicle_category_and_make_grouping() {
        let list = alloc::vec![
            v(1, "古罗帝", "义大利RSX"),
            v(2, "威皮", "公路霸者ASP"),
            v(3, "悠游", "行者ST-D"),
            v(4, "海游", "潜艇"),
            v(5, "白金汉", "斯威夫特"),
            v(6, "", "警用巡逻车"),
            v(7, "", "神秘载具"),
        ];
        assert_eq!(classify_vehicle(&list[0]), VehicleCategory::Sports);
        assert_eq!(classify_vehicle(&list[1]), VehicleCategory::Muscle);
        assert_eq!(classify_vehicle(&list[2]), VehicleCategory::SuvOffroad);
        assert_eq!(classify_vehicle(&list[3]), VehicleCategory::Boat);
        assert_eq!(classify_vehicle(&list[4]), VehicleCategory::Aircraft);
        assert_eq!(classify_vehicle(&list[5]), VehicleCategory::EmergencyMilitary);

        let by_cat = group_by_category(&list);
        assert!(!by_cat.is_empty());

        let by_make = group_by_make(&list);
        assert_eq!(by_make.last().unwrap().0, "无品牌 / 其他");
        assert_eq!(by_make.last().unwrap().1.len(), 2);
    }

    #[test]
    fn weapon_search_ranks_name_group_and_hash() {
        let w = |hash: u32, name: &str, group: &str| WeaponModel {
            weapon: Weapon::from_hash(hash),
            name: name.into(),
            group: group.into(),
            order: 0,
        };
        let list = alloc::vec![
            w(0x1111_2222, "Combat Pistol", "Pistol"),
            w(0x3333_4444, "Pistol", "Pistol"),
            w(0x5555_6666, "Assault Rifle", "Rifle"),
            w(0x7777_8888, "Pump Shotgun", "Shotgun"),
        ];
        let labels = |m: Vec<&WeaponModel>| m.into_iter().map(|w| w.name.clone()).collect::<Vec<_>>();
        assert_eq!(labels(search_weapons(&list, "pistol")), ["Pistol", "Combat Pistol"]);
        assert_eq!(labels(search_weapons(&list, "rifle")), ["Assault Rifle"]);
        assert_eq!(labels(search_weapons(&list, "shot pump")), ["Pump Shotgun"]);
        assert_eq!(labels(search_weapons(&list, "0x555566")), ["Assault Rifle"]);
        assert_eq!(search_weapons(&list, "  ").len(), 4);
    }
}
