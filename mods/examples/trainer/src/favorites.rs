//! Persistent favorites (`★ 我的收藏`) storage and category slug helpers.

use alloc::string::String;
use alloc::vec::Vec;

use zrox::catalog::VehicleCategory;

pub const STORE_KEY: &str = "favorites";
pub const STAR_PREFIX: &str = "★ ";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FavEntry {
    pub key: String,
    pub label: String,
}

pub fn strip_star(s: &str) -> &str {
    s.strip_prefix(STAR_PREFIX).unwrap_or(s)
}

pub fn with_star(s: &str) -> String {
    if s.starts_with(STAR_PREFIX) {
        String::from(s)
    } else {
        alloc::format!("{STAR_PREFIX}{s}")
    }
}

fn clean_label(s: &str) -> String {
    strip_star(s)
        .chars()
        .map(|c| match c {
            '\t' | '\r' | '\n' => ' ',
            other => other,
        })
        .collect()
}

pub fn parse(raw: &str) -> Vec<FavEntry> {
    let mut out: Vec<FavEntry> = Vec::new();
    for line in raw.lines() {
        let line = line.trim_end_matches('\r');
        if line.is_empty() {
            continue;
        }
        let (key, label) = match line.split_once('\t') {
            Some((k, l)) if !l.is_empty() => (k, strip_star(l)),
            Some((k, _)) => (k, k),
            None => (line, line),
        };
        if key.is_empty() || out.iter().any(|e| e.key == key) {
            continue;
        }
        out.push(FavEntry {
            key: String::from(key),
            label: String::from(label),
        });
    }
    out
}

pub fn serialize(list: &[FavEntry]) -> String {
    let mut out = String::new();
    for (i, e) in list.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(&e.key);
        out.push('\t');
        out.push_str(&clean_label(&e.label));
    }
    out
}

pub fn category_slug(cat: VehicleCategory) -> &'static str {
    match cat {
        VehicleCategory::Sports => "sports",
        VehicleCategory::Muscle => "muscle",
        VehicleCategory::Sedan => "sedan",
        VehicleCategory::SuvOffroad => "suv_offroad",
        VehicleCategory::Motorcycle => "motorcycle",
        VehicleCategory::Aircraft => "aircraft",
        VehicleCategory::Boat => "boat",
        VehicleCategory::EmergencyMilitary => "emergency_military",
        VehicleCategory::Commercial => "commercial",
        VehicleCategory::Other => "other",
    }
}

pub fn category_from_slug(slug: &str) -> Option<VehicleCategory> {
    match slug {
        "sports" => Some(VehicleCategory::Sports),
        "muscle" => Some(VehicleCategory::Muscle),
        "sedan" => Some(VehicleCategory::Sedan),
        "suv_offroad" => Some(VehicleCategory::SuvOffroad),
        "motorcycle" => Some(VehicleCategory::Motorcycle),
        "aircraft" => Some(VehicleCategory::Aircraft),
        "boat" => Some(VehicleCategory::Boat),
        "emergency_military" => Some(VehicleCategory::EmergencyMilitary),
        "commercial" => Some(VehicleCategory::Commercial),
        "other" => Some(VehicleCategory::Other),
        _ => None,
    }
}
