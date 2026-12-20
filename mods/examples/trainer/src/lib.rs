//! A trainer, as an example Z-ROX mod.
//!
//! **F4** opens the trainer menu: *Spawn vehicle* (every vehicle the game has, by name, with a
//! search field: type to filter, Enter to spawn) and *Player* (heal, invincible, infinite ammo,
//! infinite stamina, fast run, bullet/fire/explosion proofs, no fall damage, no ragdoll, and
//! *Character*: play as Jason, Lucia or Mandy, and back), *Vehicle* (repair, flip upright, boost,
//! invincible vehicle, engine on/off, more power) and *Weapons* (every weapon you can carry, by name) and
//! *World* (teleport to the map waypoint, time of day, freeze time, weather, slow motion, clear the
//! area). Each action shows a short message on screen. Arrows or the numpad move, Enter
//! selects, Backspace or Escape goes back.
//!
//! | Action            | Default   | What it does                                                         |
//! |-------------------|-----------|----------------------------------------------------------------------|
//! | `spawn_vehicle`   | F5        | Spawns a vehicle 5 m ahead of the player and seats them in it.       |
//! | `give_weapons`    | F6        | Gives the configured weapons with ammo and draws the first.          |
//! | `clear_wanted`    | F7        | Clears the wanted level.                                             |
//! | `never_wanted`    | F8        | Toggles "never wanted" (no wanted level, police ignore your crimes). |
//! | `invincible`      | F9        | Toggles invincibility (the player takes no damage).                  |
//! | `spawn_companion` | F10       | Spawns a ped 3 m ahead of the player, facing them.                   |
//! | `spawn_prop`      | F11       | Puts a prop on the ground 2 m ahead of the player.                   |
//! | `inspect`         | F12       | Entity inspector: logs the nearest people, vehicles and objects.     |
//! | `look`            | Shift+F12 | "What am I looking at": what lies straight ahead, shown on screen.   |
//!
//! Settings (`[mod]` in zrox.toml):
//! * `vehicle`: the vehicle to spawn, by the name the game shows (`"Banshee"`, `"Bravado Banshee"`;
//!   the best search match is used) or by 64-bit model hash. Default: the model of the nearest
//!   vehicle, or the first vehicle-cheat model this build knows when no vehicle is near.
//! * `companion` / `prop`: the ped and object models `spawn_companion` and `spawn_prop` use (64-bit
//!   model hashes). Default: the model of the nearest ped (or the player's own) and of the nearest
//!   prop. A model that isn't in memory is requested; the spawn happens once it is.
//! * `weapons`: comma-separated weapons, by name or by 32-bit hash (`0x63701876`); `ammo` (default
//!   250). No default: the game's weapon names differ from earlier games'.
//!
//! A vehicle model that isn't in memory is requested first; the vehicle appears once it has loaded
//! (within `zrox.model_wait_ms`).

#![no_std]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

mod cheats;
mod favorites;

use zrox::menu::{Event, Menu, MenuHandler, Page, Row};
use zrox::Vec3;
use zrox::{
    catalog, vehicle, CriminalStatus, DamageType, Entity, Error, Flow, Game, Key, Mod, Model,
    RelationshipLevel, Result, TaskId, VehicleModel, Weapon, WeaponModel,
};

/// How far ahead of the player the vehicle appears.
const SPAWN_DISTANCE_M: f32 = 5.0;
/// How far around the player `inspect` looks, and how many of each kind it lists.
const INSPECT_RADIUS_M: f32 = 50.0;
const INSPECT_EACH: usize = 5;
/// Where companions and props appear, ahead of the player.
const COMPANION_DISTANCE_M: f32 = 3.0;
const PROP_DISTANCE_M: f32 = 2.0;
/// How far to look for a vehicle to copy when no model is configured.
const COPY_RADIUS_M: f32 = 80.0;

zrox::register!(register);

fn register(m: &mut Mod) {
    let configured: Option<Choice> = m.setting("vehicle").map(|v| {
        let v = v.trim();
        let hash = match v.strip_prefix("0x").or_else(|| v.strip_prefix("0X")) {
            Some(hex) => u64::from_str_radix(&hex.replace('_', ""), 16).ok(),
            None => v.parse::<u64>().ok(),
        };
        match hash {
            Some(h) => Choice::Hash(Model::from_hash(h)),
            None => Choice::Name(v.into()),
        }
    });
    let weapons: Vec<Weapon> = match m.setting("weapons") {
        Some(list) => list
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|w| match w.strip_prefix("0x").map(|h| u32::from_str_radix(&h.replace('_', ""), 16)) {
                Some(Ok(hash)) => Weapon::from_hash(hash),
                _ => Weapon::from_name(w),
            })
            .collect(),
        None => Vec::new(),
    };
    let ammo = m.setting_u64("ammo").map_or(250, |a| a.min(9999) as u32);

    m.action("spawn_vehicle", Key::F5, move |g| {
        let me = g.player()?;
        if me.vehicle()?.is_some() {
            say(g, "请先下车再刷出新载具");
            return Ok(());
        }
        let model = match &configured {
            Some(Choice::Hash(m)) => *m,
            Some(Choice::Name(name)) => match g.find_vehicle_models(name).first() {
                Some(v) => v.model,
                None => return Err(Error::NotFound),
            },
            None => nearest_vehicle_model(g)?,
        };
        spawn(g, model)
    });

    m.menu(Key::F4, TrainerMenu::default());
    // Remembers how Jason, Lucia and Mandy look whenever one is around (or is the player), so a
    // switch to them can dress the new ped: a story character spawned on its own wears nothing.
    // Unloading (the menu's "Unload Z-ROX"): put back what the trainer changed; Z-ROX itself stops
    // the timers (noclip, No NPCs) and closes the menu.
    m.on_unload(|g| {
        cheats::unload(g);
        let _ = g.set_traffic_density(None);
        let _ = g.set_parked_vehicle_density(None);
        if g.player_model_changed() {
            let _ = g.restore_player_model();
        }
        if NOCLIP_ON.swap(false, core::sync::atomic::Ordering::Relaxed) {
            if let Ok(me) = g.player() {
                let _ = me.set_invincible(false);
                let _ = me.set_can_ragdoll(true);
                let _ = me.set_velocity(Vec3::new(0.0, 0.0, 0.0));
            }
        }
        Ok(())
    });
    m.on_start(|g| {
        let block = !matches!(g.store().get("block_game_input").as_deref(), Some("0" | "false" | "off"));
        g.set_block_game_input_in_menu(block);
        let _ = learn_outfits(g);
        g.every(5000, |g| {
            let _ = learn_outfits(g);
            Ok(Flow::Continue)
        });
        Ok(())
    });

    let companion = m.setting("companion").and_then(parse_hash);
    m.action("spawn_companion", Key::F10, move |g| {
        let me = g.player()?;
        let at = me.ahead(COMPANION_DISTANCE_M)?;
        let model = match companion {
            Some(m) => m,
            None => match g.peds_near(at, COPY_RADIUS_M).first() {
                Some(p) => p.model()?,
                None => me.model()?,
            },
        };
        // Facing the player.
        g.spawn_ped(model, at, me.heading()? + core::f32::consts::PI)?;
        g.notify("已生成随从")
    });

    let prop = m.setting("prop").and_then(parse_hash);
    m.action("spawn_prop", Key::F11, move |g| {
        let me = g.player()?;
        let at = me.ahead(PROP_DISTANCE_M)?;
        let model = match prop {
            Some(m) => m,
            None => {
                let near = g.objects_near(at, COPY_RADIUS_M);
                near.iter().find_map(|o| o.model().ok().filter(|m| m.hash() != 0)).ok_or(Error::NotFound)?
            }
        };
        g.spawn_object_on_ground(model, at, me.heading()?)?;
        g.notify("已放置物体")
    });

    m.action("give_weapons", Key::F6, move |g| {
        if weapons.is_empty() {
            return Err(Error::InvalidArgument("no weapons configured: set `weapons` in zrox.toml"));
        }
        let me = g.player()?;
        // The last weapon given is the one drawn, so give the first one last.
        for w in weapons.iter().rev() {
            me.give_weapon(*w, ammo)?;
        }
        Ok(())
    });

    m.action("clear_wanted", Key::F7, |g| g.player()?.clear_wanted_level());

    m.action("invincible", Key::F9, |g| {
        let me = g.player()?;
        let on = !me.is_invincible()?;
        me.set_invincible(on)?;
        zrox::log!("invincible: {}", if on { "on" } else { "off" });
        Ok(())
    });

    let mut never_wanted = false;
    m.action("never_wanted", Key::F8, move |g| {
        g.player()?.never_wanted(!never_wanted)?;
        never_wanted = !never_wanted;
        zrox::log!("never wanted: {}", if never_wanted { "on" } else { "off" });
        Ok(())
    });

    m.action("inspect", Key::F12, inspect);
    m.action("look", zrox::Chord::new(Key::F12).shift(), look);
}

/// "What am I looking at": what lies straight ahead of the player, up to 60 m, shown on screen.
fn look(g: &Game<'_>) -> Result<()> {
    let me = g.player()?;
    let eye = me.position()? + zrox::Vec3::new(0.0, 0.0, 0.6);
    let ahead = me.ahead(60.0)? + zrox::Vec3::new(0.0, 0.0, 0.6);
    let text = match g.raycast(eye, ahead, zrox::query::Hits::EVERYTHING, Some(&me.entity()))? {
        None => alloc::string::String::from("前方无物体"),
        Some(hit) => {
            let d = hit.position.distance(eye);
            match hit.entity {
                Some(e) => alloc::format!("{:?} {} 距离 {d:.1} 米", e.kind(), e.model()?),
                None => alloc::format!("世界场景（地面或建筑）距离 {d:.1} 米"),
            }
        }
    };
    zrox::log!("look: {text}");
    g.notify(&text)
}

/// Logs what is around the player: pool use, and the nearest people, vehicles and objects with
/// their model, distance, speed and health. Shows the nearest vehicle on screen.
fn inspect(g: &Game<'_>) -> Result<()> {
    for s in g.pool_stats() {
        zrox::log!("inspect: {:?} pool {}/{}", s.kind, s.count, s.capacity);
    }
    let here = g.player()?.position()?;
    let line = |e: &Entity<'_>| -> Result<alloc::string::String> {
        let (hp, max) = e.health().unwrap_or((0.0, 0.0));
        Ok(alloc::format!(
            "{:?} {} 距离 {:.1} 米, 速度 {:.1} m/s, 生命 {hp:.0}/{max:.0}",
            e.kind(),
            e.model()?,
            e.position()?.distance(here),
            e.speed().unwrap_or(0.0),
        ))
    };
    for p in g.nearby_peds(INSPECT_RADIUS_M)?.iter().take(INSPECT_EACH) {
        zrox::log!("inspect: {}", line(p)?);
    }
    for v in g.nearby_vehicles(INSPECT_RADIUS_M)?.iter().take(INSPECT_EACH) {
        zrox::log!("inspect: {}", line(v)?);
    }
    for o in g.nearby_objects(INSPECT_RADIUS_M)?.iter().take(INSPECT_EACH) {
        zrox::log!("inspect: {}{}", line(o)?, if o.is_pickup()? { " (拾取物)" } else { "" });
    }
    match g.closest_vehicle(INSPECT_RADIUS_M) {
        Ok(v) => g.notify(&line(&v)?),
        Err(Error::NotFound) => g.notify("附近没有载具"),
        Err(e) => Err(e),
    }
}

/// Spawns `model` ahead of the player and seats them in it. A model that isn't in memory yet makes
/// `spawn_vehicle` request it and return `ModelStreaming`, which makes Z-ROX run the action (or
/// timer step) again until the model is in.
fn spawn(g: &Game<'_>, model: Model) -> Result<()> {
    let me = g.player()?;
    if me.vehicle()?.is_some() {
        say(g, "请先下车再刷出新载具");
        return Ok(());
    }
    let car = g.spawn_vehicle(model, me.ahead(SPAWN_DISTANCE_M)?, me.heading()?)?;
    match me.enter(&car) {
        Ok(()) => {
            g.after(UNSTUCK_AFTER_SPAWN_MS, cheats::unstuck_after_spawn);
            say(g, "已刷出载具");
        }
        Err(err) => {
            zrox::log!("spawn: auto-seat failed ({err}); releasing player so movement stays free");
            let _ = cheats::unstuck_after_failed_seat(g);
            g.after(UNSTUCK_AFTER_FAILED_SEAT_MS, cheats::unstuck_after_failed_seat);
            g.after(UNSTUCK_AFTER_SPAWN_MS, cheats::unstuck_after_spawn);
            say(g, "载具已刷出在前方（该车型无法自动上车）");
        }
    }
    Ok(())
}

/// Follow-up release after a failed auto-seat, in case `PED_INTO_VEHICLE` stalls tasks on a later tick.
const UNSTUCK_AFTER_FAILED_SEAT_MS: u64 = 250;
/// How long after a vehicle spawn the player is released (time to be seated first).
const UNSTUCK_AFTER_SPAWN_MS: u64 = 1000;

// Menu pages, and the rows of the fixed pages.
const MAIN: u32 = 0;
const SPAWN: u32 = 1;
const PLAYER: u32 = 2;
const VEHICLE: u32 = 3;
const WEAPONS: u32 = 4;
const WORLD: u32 = 5;
const WEATHER: u32 = 6;
const MAIN_FAVORITES: usize = 0;
const MAIN_WEAPONS: usize = 5;
const MAIN_WORLD: usize = 6;
const MAIN_MONEY: usize = 7;
/// The cheat-table pages (`cheats.rs`) take the main rows 9..15.
const MAIN_CHEATS: usize = 9;
const MAIN_CHEATS_END: usize = 15;
const MAIN_BLOCK_INPUT: usize = 15;
const MAIN_UNLOAD: usize = 16;
const MONEY: u32 = 12;
const MONEY_CASH: u32 = 16;
const MONEY_BANK: u32 = 17;
const FAVORITES: u32 = 18;
const MONEY_HUB_CASH: usize = 0;
const MONEY_HUB_BANK: usize = 1;

const POCKET_GIVE_AMOUNTS: [(&str, u32); 4] = [
    ("$500", 500),
    ("$1,000", 1_000),
    ("$5,000", 5_000),
    ("$10,000", 10_000),
];
const POCKET_ROW_MAX: usize = POCKET_GIVE_AMOUNTS.len();
const POCKET_ROW_AUTO: usize = POCKET_ROW_MAX + 1;
const POCKET_REMOVE_AMOUNTS: [(&str, u32); 3] = [
    ("$1,000", 1_000),
    ("$5,000", 5_000),
    ("$10,000", 10_000),
];
const POCKET_ROW_REMOVE: usize = POCKET_ROW_AUTO + 1;
const POCKET_ROW_CLEAR: usize = POCKET_ROW_REMOVE + POCKET_REMOVE_AMOUNTS.len();

const BANK_ADD_AMOUNTS: [(&str, u64); 5] = [
    ("$10,000", 10_000),
    ("$100,000", 100_000),
    ("$1,000,000", 1_000_000),
    ("$10,000,000", 10_000_000),
    ("$100,000,000", 100_000_000),
];
const BANK_ROW_MAX: usize = BANK_ADD_AMOUNTS.len();
const BANK_ROW_AUTO: usize = BANK_ROW_MAX + 1;
const BANK_REMOVE_AMOUNTS: [(&str, u64); 4] = [
    ("$10,000", 10_000),
    ("$100,000", 100_000),
    ("$1,000,000", 1_000_000),
    ("$10,000,000", 10_000_000),
];
const BANK_ROW_REMOVE: usize = BANK_ROW_AUTO + 1;
const BANK_ROW_RESET_100K: usize = BANK_ROW_REMOVE + BANK_REMOVE_AMOUNTS.len();

/// Periodic top-up amounts & interval for "Auto pocket cash" and "Auto bank money".
const AUTO_POCKET_CASH: u32 = 5_000;
const AUTO_BANK_CASH: u64 = 100_000;
const AUTO_CASH_MS: u64 = 3000;
/// Whether noclip is on (for the unload hook, which can't reach the menu's state).
static NOCLIP_ON: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
const WORLD_TELEPORT: usize = 0;
/// World rows 1..=4: these times of day.
const TIMES: [(&str, u32); 4] = [("早晨", 8), ("正午", 12), ("傍晚", 19), ("夜晚", 0)];
const WORLD_FREEZE: usize = 5;
const WORLD_WEATHER: usize = 6;
const WORLD_SLOW: usize = 7;
const WORLD_CLEAR: usize = 8;
const WORLD_SKIP_MISSION: usize = 9;
const WORLD_SKIP_CHECKPOINT: usize = 10;
const WORLD_SKIP_CUTSCENE: usize = 11;
const WORLD_NO_NPCS: usize = 12;
/// The slow-motion scale.
const SLOW: f32 = 0.3;
/// The radius "Clear area" clears, in metres.
const CLEAR_RADIUS: f32 = 60.0;
/// "No NPCs" clears this far: everything the game has loaded around the player.
const NO_NPCS_RADIUS: f32 = 500.0;
/// Rounds given with a weapon from the menu.
const MENU_AMMO: u32 = 250;
const MAIN_SPAWN: usize = 2;
const MAIN_PLAYER: usize = 3;
const MAIN_VEHICLE: usize = 4;
const VEHICLE_REPAIR: usize = 0;
const VEHICLE_FLIP: usize = 1;
const VEHICLE_BOOST: usize = 2;
const VEHICLE_INVINCIBLE: usize = 3;
const VEHICLE_ENGINE: usize = 4;
const VEHICLE_POWER: usize = 5;
/// The power change "More power" applies, in percent.
const POWER_PERCENT: f32 = 50.0;
/// The speed "Boost" sends the vehicle forward at, in m/s (about 180 km/h).
const BOOST_SPEED: f32 = 50.0;
const PLAYER_HEAL: usize = 0;
const PLAYER_INVINCIBLE: usize = 1;
const PLAYER_AMMO: usize = 2;
const PLAYER_STAMINA: usize = 3;
const PLAYER_FOCUS: usize = 4;
const PLAYER_RUN: usize = 5;
const PLAYER_BULLET: usize = 6;
const PLAYER_FIRE: usize = 7;
const PLAYER_EXPLOSION: usize = 8;
const PLAYER_FALL: usize = 9;
const PLAYER_RAGDOLL: usize = 10;
const PLAYER_CHARACTER: usize = 11;
const PLAYER_RELATIONSHIP: usize = 12;
const PLAYER_CRIMINAL: usize = 13;
const PLAYER_NOCLIP: usize = 14;
/// Noclip speeds, m/s: normal and while sprint is held.
const NOCLIP_SPEED: f32 = 10.0;
const NOCLIP_FAST: f32 = 40.0;
const CHARACTER: u32 = 7;
const RELATIONSHIP: u32 = 8;
const CRIMINAL: u32 = 9;
const CLOTHES: u32 = 10;
const CLOTHES_PART: u32 = 11;
const SPAWN_HUB: u32 = 13;
const SPAWN_TYPES: u32 = 14;
const SPAWN_MAKES: u32 = 15;
/// Unnamed worn parts known to be clothing (most people's clothes have no item name).
const KNOWN_CLOTHING: [(u32, &str); 2] = [(0x016A_3A89, "短裤 (Shorts)"), (0xD4E2_C10D, "衬衫 (Shirt)")];
/// Characters for the Character page: the name shown and the ped model.
const CHARACTERS: [(&str, Model); 3] = [
    ("杰森 (Jason)", Model::from_hash(0xFBF1_DAE4_1545_B75D)),
    ("露西娅 (Lucia)", Model::from_hash(0x6B13_B6B4_3F95_9856)),
    ("曼迪 (Mandy)", Model::from_hash(0x9546_0BFD_B390_7738)),
];
/// The sprint multiplier of "Fast run".
const FAST_RUN: f32 = 1.5;

/// The trainer menu: a vehicle picker and the player's abilities.
#[derive(Default)]
struct TrainerMenu {
    /// Every vehicle model, read when the picker first opens.
    vehicles: Vec<VehicleModel>,
    /// Active vehicle subset being browsed/searched on `SPAWN` (all, one type, or one brand).
    spawn_scope: Vec<VehicleModel>,
    /// Categories listed on `SPAWN_TYPES`, in row order.
    spawn_types: Vec<catalog::VehicleCategory>,
    /// All grouped brands `(name, vehicle count)` for `SPAWN_MAKES`.
    spawn_makes_all: Vec<(String, usize)>,
    /// Filtered brands currently shown on `SPAWN_MAKES`, in row order.
    spawn_makes_listed: Vec<String>,
    /// The models on the picker page, in row order.
    listed: Vec<Model>,
    /// The weapons on the weapons page, in row order.
    weapons: Vec<Weapon>,
    /// The weather types on the weather page after "Natural", in row order.
    weathers: Vec<u32>,
    /// Whether "Skip checkpoint on fail" is enabled.
    skip_checkpoint: bool,
    /// Periodic re-apply task while `skip_checkpoint` is enabled (mission scripts reload on retry).
    skip_task: Option<TaskId>,
    /// Fixed Jason & Lucia relationship level, if pinned.
    fixed_relationship: Option<RelationshipLevel>,
    /// Periodic re-apply task while `fixed_relationship` is set.
    relationship_task: Option<TaskId>,
    /// Fixed criminal profile (temperament) level, if pinned.
    fixed_criminal: Option<CriminalStatus>,
    /// Periodic re-apply task while `fixed_criminal` is set.
    criminal_task: Option<TaskId>,
    /// The noclip mover while noclip is on.
    noclip_task: Option<TaskId>,
    /// Invincible and can-ragdoll as they were before noclip.
    noclip_restore: Option<(bool, bool)>,
    /// What the player wore before clothes were first taken off ("Put clothes back").
    clothes_before: Option<zrox::appearance::Outfit>,
    /// The clothing items on the Clothes page, in row order.
    clothes_listed: Vec<u32>,
    /// How many of `clothes_listed` are clothing (the rest are unnamed parts).
    clothes_named: usize,
    /// The unnamed part whose page is open.
    part_selected: Option<u32>,
    /// Whether "No NPCs" is on.
    no_npcs: bool,
    /// Periodic clearing of the people around the player while `no_npcs` is on.
    no_npcs_task: Option<TaskId>,
    /// The periodic pocket-cash top-up task while "自动补充身上现金" is on.
    auto_cash_task: Option<TaskId>,
    /// The periodic bank deposit task while "自动刷银行存款" is on.
    auto_bank_task: Option<TaskId>,
    /// The cheats ported from the Cheat Engine table.
    cheats: cheats::Cheats,
    /// Saved favorite entries (`★ 我的收藏`), persisted in `store.txt`.
    favorites: Vec<favorites::FavEntry>,
    /// Whether `favorites` has been loaded from `g.store()`.
    favs_loaded: bool,
}

fn outfit_key(model: Model) -> String {
    alloc::format!("outfit.{:016x}", model.hash())
}

fn item_list(items: &[zrox::appearance::Item]) -> String {
    items.iter().map(|i| alloc::format!("{:08x}:{}", i.hash, i.variant)).collect::<Vec<_>>().join(",")
}

/// Saves what `ped` wears as `model`'s outfit, when it wears something and that is new.
fn remember_outfit(g: &Game<'_>, name: &str, model: Model, ped: &zrox::Ped<'_>) -> Result<()> {
    let o = zrox::appearance::Outfit::of(g, ped)?;
    let items = o.items(g);
    o.release(g);
    if items.is_empty() {
        return Ok(());
    }
    let list = item_list(&items);
    let key = outfit_key(model);
    if g.store().get(&key).as_deref() != Some(list.as_str()) {
        g.store().set(&key, &list)?;
        zrox::log!("outfit: remembered {name} ({} items)", items.len());
    }
    Ok(())
}

/// Looks at the player (unless playing as someone else) and the peds around for the story
/// characters, and remembers their outfits.
fn learn_outfits(g: &Game<'_>) -> Result<()> {
    if !g.player_model_changed() {
        let me = g.player()?;
        if let Ok(model) = me.model() {
            if let Some(&(name, _)) = CHARACTERS.iter().find(|(_, m)| *m == model) {
                let _ = remember_outfit(g, name, model, &me);
            }
        }
    }
    for ped in g.nearby_peds(150.0)? {
        let Ok(model) = ped.model() else { continue };
        if let Some(&(name, _)) = CHARACTERS.iter().find(|(_, m)| *m == model) {
            let _ = remember_outfit(g, name, model, &ped);
        }
    }
    Ok(())
}

/// An outfit list as saved (`hash:variant,...`), as a new outfit.
fn outfit_from_list(g: &Game<'_>, list: &str) -> Option<zrox::appearance::Outfit> {
    if list.is_empty() {
        return None;
    }
    let o = zrox::appearance::Outfit::new(g).ok()?;
    for part in list.split(',') {
        let (h, v) = part.split_once(':')?;
        let item = zrox::appearance::Item { hash: u32::from_str_radix(h, 16).ok()?, variant: v.parse().ok()? };
        if o.add(g, item).is_err() {
            o.release(g);
            return None;
        }
    }
    Some(o)
}

/// Dresses a character the player just switched to, when it wears nothing of its own, in the
/// outfit remembered for it.
fn dress_switched(g: &Game<'_>, name: &'static str, model: Model) -> Result<()> {
    let list = g.store().get(&outfit_key(model));
    if list.is_none() {
        let me = g.player()?;
        let worn = zrox::appearance::Outfit::of(g, &*me).map_or(0, |o| {
            let n = o.items(g).len();
            o.release(g);
            n
        });
        if worn == 0 {
            // Nothing worn means nothing drawn: don't leave the player invisible.
            g.restore_player_model()?;
            say(g, &alloc::format!("{name} 尚未记录外观（直接切换会隐身）：请先靠近该角色一次后再试"));
        }
        return Ok(());
    }
    dress(g, name, list, false)
}

/// The Character page: the story characters, yourself, clothes, and the people saved with
/// "Save the person nearest me".
fn character_page(g: &Game<'_>) -> Page {
    let mut rows: Vec<Row> = CHARACTERS.iter().map(|&(name, _)| Row::action(name)).collect();
    rows.push(Row::action("还原自身角色").description("切回你原本的主角形象。"));
    rows.push(Row::action("脱掉全部衣物").description("脱下所有已穿戴衣物；保留头部、发型与身体。"));
    rows.push(Row::action("穿回原本衣物").description("恢复脱衣前穿戴的整套服饰。"));
    rows.push(Row::submenu("逐件管理衣物").description("按名称列出当前穿戴的每一件服饰，选中即可脱下。"));
    rows.push(Row::action("保存身边最近的路人").description("复制身边 15 米内最近人物的模型与完整外观。"));
    let count = g.store().get("people").and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
    for n in 1..=count {
        rows.push(Row::action(alloc::format!("已保存角色 {n}")).description("切换为该已保存角色，外观与保存时完全一致。"));
    }
    Page::new(CHARACTER, "角色换装", rows)
}

/// Saves the closest person: model and everything they wear. Returns the new entry's name and how
/// many items it holds.
fn save_nearest_person(g: &Game<'_>) -> Result<(String, usize)> {
    let peds = g.nearby_peds(15.0)?;
    let Some(ped) = peds.first() else {
        say(g, "15 米内无人");
        return Err(Error::NotFound);
    };
    let model = ped.model()?;
    let o = zrox::appearance::Outfit::of(g, ped)?;
    let items = o.items(g);
    o.release(g);
    let n = g.store().get("people").and_then(|v| v.parse::<usize>().ok()).unwrap_or(0) + 1;
    g.store().set(&alloc::format!("person.{n}"), alloc::format!("{:016x}|{}", model.hash(), item_list(&items)))?;
    g.store().set("people", n)?;
    zrox::log!("person {n}: saved model {:016x} with {} items", model.hash(), items.len());
    Ok((alloc::format!("已保存角色 {n}"), items.len()))
}

/// Saved person `n`: model and outfit list.
fn saved_person(g: &Game<'_>, n: usize) -> Option<(Model, String)> {
    let v = g.store().get(&alloc::format!("person.{n}"))?;
    let (m, list) = v.split_once('|')?;
    Some((Model::from_hash(u64::from_str_radix(m, 16).ok()?), list.into()))
}

/// Dresses the player in `list` (an outfit as saved): when they wear nothing of their own, or
/// always with `force` (a saved person's exact look).
fn dress(g: &Game<'_>, name: &str, list: Option<String>, force: bool) -> Result<()> {
    let name: String = name.into();
    let me = g.player()?;
    let own = match zrox::appearance::Outfit::of(g, &*me) {
        Ok(o) => {
            let items = o.items(g);
            o.release(g);
            items.len()
        }
        Err(_) => 0,
    };
    zrox::log!("character {name}: wears {own} item(s) of its own");
    if own > 0 && !force {
        return Ok(());
    }
    let Some(outfit) = list.as_deref().and_then(|l| outfit_from_list(g, l)) else {
        return Ok(());
    };
    let who = name.clone();
    let r = outfit.apply(g, &*me, move |g, r| {
        let name = who;
        match &r {
            Ok(()) => zrox::log!("character {name}: dressed in {name}'s outfit"),
            Err(e) => zrox::log!("character {name}: dressing failed: {e}"),
        }
        outfit.release(g);
        Ok(())
    });
    if let Err(e) = r {
        zrox::log!("character {name}: dressing failed: {e}");
        outfit.release(g);
    }
    Ok(())
}

/// One noclip move: the player flies where the gameplay camera looks, by the left stick, through
/// anything, with gravity cancelled.
fn noclip_step(g: &Game<'_>, last: &mut u64) -> Result<()> {
    use zrox::controls;
    let now = g.now_ms();
    let dt = (now.saturating_sub(*last) as f32 / 1000.0).min(0.25);
    *last = now;
    let me = g.player()?;
    let fwd = zrox::look_direction(g.gameplay_camera().rotation);
    let flat = Vec3::new(fwd.x, fwd.y, 0.0).length().max(1e-3);
    let right = Vec3::new(fwd.y / flat, -fwd.x / flat, 0.0);
    let ahead = -controls::value(g, controls::MOVE_UD);
    let side = controls::value(g, controls::MOVE_LR);
    let mut dir = fwd * ahead + right * side;
    if controls::pressed(g, controls::JUMP) {
        dir = dir + Vec3::new(0.0, 0.0, 1.0);
    }
    if controls::pressed(g, controls::DUCK) {
        dir = dir + Vec3::new(0.0, 0.0, -1.0);
    }
    let speed = if controls::pressed(g, controls::SPRINT) { NOCLIP_FAST } else { NOCLIP_SPEED };
    let pos = me.position()?;
    me.set_position(pos + dir * (speed * dt))?;
    let _ = me.set_velocity(Vec3::new(0.0, 0.0, 0.0));
    let _ = me.set_heading(zrox::heading_of(fwd));
    Ok(())
}

/// Unnamed parts the player marked as clothing ("Remember as clothing").
fn learned_clothing(g: &Game<'_>) -> Vec<u32> {
    g.store()
        .get("clothing")
        .map(|v| v.split(',').filter_map(|h| u32::from_str_radix(h.trim(), 16).ok()).collect())
        .unwrap_or_default()
}

/// The item kind of hairstyles (and the like): an item definition with a name, but not clothing.
const ITEM_KIND_HAIR: u32 = 0xB9B4_0A57;

/// The clothing the ped wears: the worn items the game defines as items (with a name), except
/// hair. Head and body are worn items too but aren't item definitions, so they're left out.
fn worn_clothes(g: &Game<'_>, ped: &zrox::Ped<'_>) -> Result<Vec<(u32, String)>> {
    let o = zrox::appearance::Outfit::of(g, ped)?;
    let items = o.items(g);
    o.release(g);
    let learned = learned_clothing(g);
    Ok(items
        .into_iter()
        .filter_map(|i| {
            if let Some(&(_, name)) = KNOWN_CLOTHING.iter().find(|(h, _)| *h == i.hash) {
                return Some((i.hash, name.into()));
            }
            if learned.contains(&i.hash) {
                return Some((i.hash, alloc::format!("已标记服饰 {:08x}", i.hash)));
            }
            let info = g.item_info(zrox::Item::from_hash(i.hash))?;
            if info.is_weapon || info.kind == ITEM_KIND_HAIR {
                return None;
            }
            Some((i.hash, info.name.unwrap_or_else(|| alloc::format!("服饰部件 {:08x}", i.hash))))
        })
        .collect())
}

/// Formats a signed dollar amount with thousand separators (e.g. `$1,234,567`).
fn fmt_money(amount: i64) -> String {
    let neg = amount < 0;
    let abs = amount.unsigned_abs();
    let digits = alloc::format!("{abs}");
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3 + 2);
    if neg {
        grouped.push('-');
    }
    grouped.push('$');
    let len = digits.len();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (len - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    grouped
}

/// Shows a user-friendly Chinese notification for wallet operation errors.
fn report_wallet_err(g: &Game<'_>, err: Error) {
    match err {
        Error::Refused(msg) if msg.contains("20,000") => {
            say(g, "身上现金已达 $20,000 安全上限，大额资金请前往「银行账户」");
        }
        Error::Refused(msg) if msg.contains("999,999,999") => {
            say(g, "银行账户余额已达 $999,999,999 上限");
        }
        Error::Refused(msg) if msg.contains("minimum") => {
            say(g, "银行账户已处于最低安全余额");
        }
        Error::Refused(msg) if msg.contains("couldn't accept more money") => {
            say(g, "银行账户无法存入更多资金，请确认角色已完全进入游戏");
        }
        Error::Refused(msg) if msg.contains("refused the withdrawal") => {
            say(g, "银行账户拒绝了本次扣款请求，请确认角色已完全进入游戏");
        }
        Error::NotFound => say(g, "暂未找到该资金槽位，请确认已进入剧情存档"),
        Error::NotReady => say(g, "角色背包尚未就绪，请稍后再试"),
        Error::Unsupported(_) => say(g, "当前游戏版本暂不支持该钱包底层读写"),
        other => say(g, &alloc::format!("钱包操作失败: {other}")),
    }
}

/// Logs `msg` and shows it on screen.
fn say(g: &Game<'_>, msg: &str) {
    zrox::log!("{msg}");
    let _ = g.notify(msg);
}

impl TrainerMenu {
    /// Fills the picker with the vehicles in `spawn_scope` matching `query`.
    fn list(&mut self, query: &str) -> Vec<Row> {
        let found = catalog::search(&self.spawn_scope, query);
        self.listed = found.iter().map(|v| v.model).collect();
        found
            .into_iter()
            .map(|v| {
                let name = if v.name.is_empty() { v.label() } else { v.name.clone() };
                Row::action(name).detail(v.make.clone())
            })
            .collect()
    }

    /// Fills `SPAWN_MAKES` with brands matching `query` (supports Pinyin initials/full/text).
    fn list_makes(&mut self, query: &str) -> Vec<Row> {
        let mut matched: Vec<(u8, usize)> = self
            .spawn_makes_all
            .iter()
            .enumerate()
            .filter_map(|(idx, (make, _))| catalog::search_text(make, query).map(|rank| (rank, idx)))
            .collect();
        matched.sort_by_key(|&(rank, idx)| (rank, idx));
        self.spawn_makes_listed = matched
            .iter()
            .map(|&(_, idx)| self.spawn_makes_all[idx].0.clone())
            .collect();
        matched
            .into_iter()
            .map(|(_, idx)| {
                let (ref make, count) = self.spawn_makes_all[idx];
                Row::submenu(make.clone()).detail(alloc::format!("{count} 辆"))
            })
            .collect()
    }

    /// The player page, showing what is on now.
    fn player_page(&self, g: &Game<'_>) -> Result<Page> {
        let me = g.player()?;
        let rel_desc = match self.fixed_relationship {
            Some(lvl) => alloc::format!("已锁定为：{}。", relationship_label(lvl)),
            None => alloc::string::String::from("锁定杰森与露西娅的感情亲密度等级 (1-4)。"),
        };
        let crim_desc = match self.fixed_criminal {
            Some(st) => alloc::format!("已锁定为：{}。", criminal_label(st)),
            None => alloc::string::String::from("锁定杰森与露西娅的犯罪倾向风格 (1-4)。"),
        };
        Ok(Page::new(
            PLAYER,
            "角色属性",
            alloc::vec![
                Row::action("立即回满生命").description("恢复全部生命值；若处于濒死或倒地状态则立即扶起。"),
                Row::toggle("角色无敌", me.is_invincible()?).description("免疫来自任何来源的伤害。"),
                Row::toggle("无限弹药", me.has_infinite_ammo()).description("无需换弹，且备弹永远不会减少。"),
                Row::toggle("无限体力", me.has_infinite_stamina()?).description("冲刺与游泳永远不会耗尽体力。"),
                Row::toggle("无限专注", g.has_infinite_focus()).description("开启专注模式时不消耗专注槽（不改动上限，正常充能不受影响）。"),
                Row::toggle("快速奔跑", me.run_speed() > 1.0).description("奔跑速度提升至原本的 1.5 倍。"),
                Row::toggle("防弹保护", me.is_proof(DamageType::BULLET)?).description("免疫枪械子弹伤害。"),
                Row::toggle("防火保护", me.is_proof(DamageType::FIRE)?).description("免疫火焰灼烧伤害。"),
                Row::toggle("防爆保护", me.is_proof(DamageType::EXPLOSION)?).description("免疫爆炸冲击伤害。"),
                Row::toggle("免疫摔伤", me.is_proof(DamageType::FALL)?).description("从高处坠落不会受到任何伤害。"),
                Row::toggle("关闭布娃娃物理", !me.can_ragdoll()?).description("受到撞击或冲击时依然保持站立不倒。"),
                Row::submenu("角色换装").description(if g.player_model_changed() { "当前正在使用其他角色模型。" } else { "切换扮演其他角色或管理服饰。" }),
                Row::submenu("感情关系等级").description(rel_desc),
                Row::submenu("犯罪倾向状态").description(crim_desc),
                Row::toggle("穿墙飞行 (Noclip)", self.noclip_task.is_some())
                    .description("沿镜头方向无视障碍飞行。冲刺键：加速；跳跃键：上升；蹲伏键：下降。"),
            ],
        ))
    }

    fn read_cash_and_bank(&self, g: &Game<'_>) -> (Option<i64>, Option<i64>) {
        if let Ok(b) = g.wallet_balances() {
            return (Some(b.cash), Some(b.bank));
        }
        let cash = g.player().and_then(|p| p.cash()).ok().map(i64::from);
        (cash, None)
    }

    /// The money hub: separate Pocket Cash and Bank Account (BuckMe) submenus with live balances.
    fn money_page(&self, g: &Game<'_>) -> Page {
        let (cash, bank) = self.read_cash_and_bank(g);
        let cash_detail = cash.map(fmt_money).unwrap_or_else(|| String::from("未知"));
        let bank_detail = bank.map(fmt_money).unwrap_or_else(|| String::from("未知"));
        Page::new(
            MONEY,
            "金钱管理",
            alloc::vec![
                Row::submenu("身上现金")
                    .detail(cash_detail)
                    .description("管理随身钱包现金（故事模式安全上限 $20,000，超出可能影响商店付款）。"),
                Row::submenu("银行账户 (BuckMe)")
                    .detail(bank_detail)
                    .description("管理 BuckMe 银行账户存款（上限 $999,999,999，大额消费优先从银行扣款）。"),
            ],
        )
    }

    /// Pocket Cash page (`MONEY_CASH`).
    fn money_cash_page(&self, g: &Game<'_>) -> Page {
        let (cash, _) = self.read_cash_and_bank(g);
        let mut rows: Vec<Row> = POCKET_GIVE_AMOUNTS
            .iter()
            .map(|(label, _)| {
                Row::action(alloc::format!("增加现金 {label}"))
                    .description("向随身钱包增加现金（自动限制不超过 $20,000 安全上限）。")
            })
            .collect();
        rows.push(
            Row::action("补满身上现金 ($20,000 上限)")
                .description("将随身钱包直接补充至 $20,000 安全上限。"),
        );
        rows.push(
            Row::toggle("自动补充身上现金", self.auto_cash_task.is_some()).description(alloc::format!(
                "开启后每 {} 秒自动将身上现金补充至多 ${AUTO_POCKET_CASH}（上限 $20,000）。",
                AUTO_CASH_MS / 1000
            )),
        );
        rows.extend(POCKET_REMOVE_AMOUNTS.iter().map(|(label, _)| {
            Row::action(alloc::format!("扣除现金 {label}")).description("从随身钱包扣除对应现金。")
        }));
        rows.push(Row::action("清空全部身上现金").description("将随身钱包现金清零（不影响银行存款）。"));
        let title = match cash {
            Some(c) => alloc::format!("身上现金 ({} / $20,000)", fmt_money(c)),
            None => String::from("身上现金 (上限 $20,000)"),
        };
        Page::new(MONEY_CASH, title, rows)
    }

    fn refresh_bank_title_val(&self, menu: &mut Menu, amount: i64) {
        if let Some(p) = menu.page_mut() {
            if p.id == MONEY_BANK {
                p.title = alloc::format!("银行账户 ({})", fmt_money(amount));
            }
        }
    }

    /// Bank Account / BuckMe page (`MONEY_BANK`).
    fn money_bank_page(&self, g: &Game<'_>) -> Page {
        let (_, bank) = self.read_cash_and_bank(g);
        let mut rows: Vec<Row> = BANK_ADD_AMOUNTS
            .iter()
            .map(|(label, _)| {
                Row::action(alloc::format!("银行存入 {label}"))
                    .description("向 BuckMe 银行账户存入资金（上限 $999,999,999）。")
            })
            .collect();
        rows.push(
            Row::action("银行拉满 ($999,999,999)")
                .description("将银行账户总存款设为 $999,999,999 上限。"),
        );
        rows.push(
            Row::toggle("自动刷银行存款", self.auto_bank_task.is_some()).description(alloc::format!(
                "开启后每 {} 秒向银行账户自动存入 {}。",
                AUTO_CASH_MS / 1000,
                fmt_money(AUTO_BANK_CASH as i64)
            )),
        );
        rows.extend(BANK_REMOVE_AMOUNTS.iter().map(|(label, _)| {
            Row::action(alloc::format!("银行扣除 {label}"))
                .description("从银行账户扣除对应资金。")
        }));
        rows.push(
            Row::action("重置银行余额为 $100,000")
                .description("将银行账户总存款快速调整回 $100,000。"),
        );
        let title = match bank {
            Some(b) => alloc::format!("银行账户 ({})", fmt_money(b)),
            None => String::from("银行账户 (BuckMe)"),
        };
        Page::new(MONEY_BANK, title, rows)
    }

    fn relationship_rows(&self) -> Vec<Row> {
        let mut rows = alloc::vec![
            Row::action("自然变化")
                .detail(if self.fixed_relationship.is_none() { "当前" } else { "" })
                .description("跟随剧情自然变化，不再锁定。"),
        ];
        for level in RelationshipLevel::ALL {
            rows.push(
                Row::action(relationship_label(level))
                    .detail(if self.fixed_relationship == Some(level) { "已锁定" } else { "" }),
            );
        }
        rows
    }

    fn criminal_rows(&self) -> Vec<Row> {
        let mut rows = alloc::vec![
            Row::action("自然变化")
                .detail(if self.fixed_criminal.is_none() { "当前" } else { "" })
                .description("跟随游戏行为自然变化，不再锁定。"),
        ];
        for status in CriminalStatus::ALL {
            rows.push(
                Row::action(criminal_label(status))
                    .detail(if self.fixed_criminal == Some(status) { "已锁定" } else { "" }),
            );
        }
        rows
    }
}

/// Runs `f` on the vehicle the player is in.
fn with_vehicle<T>(g: &Game<'_>, f: impl FnOnce(&zrox::Vehicle<'_>) -> Result<T>) -> Result<T> {
    let me = g.player()?;
    let v = me.vehicle()?.ok_or(Error::Refused("you're not in a vehicle"))?;
    f(&v)
}

impl TrainerMenu {
    /// The vehicle page, showing what is on now.
    fn vehicle_page(g: &Game<'_>) -> Page {
        let invincible = with_vehicle(g, |v| v.is_invincible()).unwrap_or(false);
        let engine = with_vehicle(g, |v| v.is_engine_on()).unwrap_or(false);
        let power = with_vehicle(g, |v| v.power_percent()).unwrap_or(0.0) > 0.0;
        Page::new(
            VEHICLE,
            "载具功能",
            alloc::vec![
                Row::action("修复并洗净").description("立即修复并清洁你当前乘坐的载具。"),
                Row::action("翻正载具").description("将倾覆的载具摆正回到车轮上。"),
                Row::action("向前推进").description("赋予当前载具向前的瞬间冲力。"),
                Row::toggle("载具无敌", invincible).description("当前乘坐的载具不会受到任何损坏。"),
                Row::toggle("引擎开关", engine).description("启动或熄灭引擎；熄火后会保持关闭状态。"),
                Row::toggle("增强动力", power).description("极速与牵引力额外提升 50%。"),
            ],
        )
    }
}

impl TrainerMenu {
    /// What the player wears, piece by piece, by name.
    /// Everything the player wears: named clothing first, then the unnamed parts (most people's
    /// clothes are unnamed, like their head and body), each one selectable to take it off.
    fn clothes_page(&mut self, g: &Game<'_>) -> Result<Page> {
        let me = g.player()?;
        let clothes = worn_clothes(g, &*me)?;
        let o = zrox::appearance::Outfit::of(g, &*me)?;
        let all = o.items(g);
        o.release(g);
        self.clothes_listed = clothes.iter().map(|(h, _)| *h).collect();
        self.clothes_named = clothes.len();
        let mut rows: Vec<Row> = clothes
            .into_iter()
            .map(|(_, name)| Row::action(name).description("服饰部件：选中即可脱下。"))
            .collect();
        let mut part = 0;
        for i in all {
            if self.clothes_listed.contains(&i.hash) {
                continue;
            }
            let hair = g.item_info(zrox::Item::from_hash(i.hash)).is_some_and(|info| info.kind == ITEM_KIND_HAIR);
            part += 1;
            self.clothes_listed.push(i.hash);
            let (label, what) = if hair {
                (alloc::format!("发型 {:08x}", i.hash), "发型组件。")
            } else {
                (
                    alloc::format!("未命名部件 {part} ({:08x})", i.hash),
                    "未命名外观部件（衣物、头部或身体）。脱下可查看效果，穿回原本衣物可还原。",
                )
            };
            rows.push(Row::action(label).description(what));
        }
        if rows.is_empty() {
            rows.push(Row::action("(无穿戴)").description("当前未穿戴任何可管理服饰。"));
        }
        Ok(Page::new(CLOTHES, "逐件管理衣物", rows))
    }
}

impl TrainerMenu {
    /// The world page, showing what is on now.
    fn world_page(&self, g: &Game<'_>) -> Page {
        let (h, m) = g.clock();
        let mut rows = alloc::vec![
            Row::action("传送至地图标记点").description("将角色（或连同当前载具一起）传送至地图路径标记点。")
        ];
        for (name, hour) in TIMES {
            rows.push(Row::action(name).detail(alloc::format!("{hour}:00")));
        }
        rows.push(Row::toggle("冻结时间", g.is_clock_frozen()).description(alloc::format!("当前游戏时间 {h}:{m:02}。")));
        rows.push(Row::submenu("天气控制"));
        rows.push(Row::toggle("子弹时间 (慢动作)", g.slow_motion().is_some()));
        rows.push(Row::action("清理周围区域").description("清除周围的车辆与行人 NPC。"));
        rows.push(Row::action("跳过当前任务").description("直接判定通过并跳过当前主线任务。"));
        rows.push(
            Row::toggle("失败时允许跳过检查点", self.skip_checkpoint)
                .description("任务失败界面始终显示“跳过检查点 (X)”选项。"),
        );
        rows.push(Row::action("跳过过场动画").description("立即跳过当前正在播放的过场动画。"));
        rows.push(
            Row::toggle("清空全城 NPC", self.no_npcs)
                .description("移除行驶车辆与停放车辆，并持续清除附近行人。"),
        );
        Page::new(WORLD, "世界控制", rows)
    }
}

fn relationship_label(level: RelationshipLevel) -> &'static str {
    match level {
        RelationshipLevel::RunningOnEmpty => "1/4 - 感情耗尽 (Running on Empty)",
        RelationshipLevel::NotSoHot => "2/4 - 关系平淡 (Not So Hot)",
        RelationshipLevel::CrazyInLove => "3/4 - 疯狂热恋 (Crazy in Love)",
        RelationshipLevel::HotTogether => "4/4 - 炽热如火 (Hot Together)",
    }
}

fn criminal_label(status: CriminalStatus) -> &'static str {
    match status {
        CriminalStatus::Psycho => "1/4 - 精神失常 (Psycho)",
        CriminalStatus::Violent => "2/4 - 暴力狂徒 (Violent)",
        CriminalStatus::Hardened => "3/4 - 久经沙场 (Hardened)",
        CriminalStatus::Professional => "4/4 - 职业罪犯 (Professional)",
    }
}

fn main_cheat_pages() -> [u32; 6] {
    [
        cheats::STEALTH,
        cheats::PLAYER2,
        cheats::VEHICLE2,
        cheats::WORLD2,
        cheats::TELEPORT,
        cheats::CODES,
    ]
}

const FAV_HINT: &str = "（按 Tab / 小键盘* / 手柄 Y 移出收藏）";

impl TrainerMenu {
    fn ensure_favorites_loaded(&mut self, g: &Game<'_>) {
        if !self.favs_loaded {
            let raw = g.store().get(favorites::STORE_KEY).unwrap_or_default();
            self.favorites = favorites::parse(&raw);
            self.favs_loaded = true;
        }
    }

    fn save_favorites(&self, g: &Game<'_>) {
        let _ = g
            .store()
            .set(favorites::STORE_KEY, favorites::serialize(&self.favorites));
        let _ = g.store().save();
    }

    fn is_favorited(&self, key: &str) -> bool {
        self.favorites.iter().any(|e| e.key == key)
    }

    fn sync_main_favorites_row(&self, menu: &mut Menu) {
        if let Some(main) = menu.page_at_mut(0) {
            if main.id == MAIN {
                if let Some(r) = main.rows.get_mut(MAIN_FAVORITES) {
                    r.detail = alloc::format!("{} 项", self.favorites.len());
                }
            }
        }
    }

    fn fav_entry_for_row(&self, page: u32, row: usize, r: &Row) -> Option<favorites::FavEntry> {
        let key: String = match page {
            MAIN => {
                if row == MAIN_FAVORITES || row == MAIN_UNLOAD {
                    return None;
                } else if row == cheats::MAIN_FPS {
                    String::from("main:fps")
                } else if row == MAIN_SPAWN {
                    String::from("sub:spawn_hub")
                } else if row == MAIN_PLAYER {
                    String::from("sub:player")
                } else if row == MAIN_VEHICLE {
                    String::from("sub:vehicle")
                } else if row == MAIN_WEAPONS {
                    String::from("sub:weapons")
                } else if row == MAIN_WORLD {
                    String::from("sub:world")
                } else if row == MAIN_MONEY {
                    String::from("sub:money")
                } else if row == cheats::MAIN_UNSTUCK {
                    String::from("main:unstuck")
                } else if (MAIN_CHEATS..MAIN_CHEATS_END).contains(&row) {
                    let pid = main_cheat_pages()[row - MAIN_CHEATS];
                    alloc::format!("sub:cheat:{pid}")
                } else if row == MAIN_BLOCK_INPUT {
                    String::from("main:block_input")
                } else {
                    return None;
                }
            }
            SPAWN_HUB => match row {
                0 => String::from("sub:spawn_all"),
                1 => String::from("sub:spawn_types"),
                2 => String::from("sub:spawn_makes"),
                _ => return None,
            },
            SPAWN_TYPES => {
                let &cat = self.spawn_types.get(row)?;
                alloc::format!("vcat:{}", favorites::category_slug(cat))
            }
            SPAWN_MAKES => {
                let make = self.spawn_makes_listed.get(row)?;
                alloc::format!("vmake:{make}")
            }
            SPAWN => {
                let &model = self.listed.get(row)?;
                alloc::format!("veh:{:016x}", model.hash())
            }
            WEAPONS => {
                let &w = self.weapons.get(row)?;
                alloc::format!("wpn:{:08x}", w.hash())
            }
            WEATHER => {
                if row == 0 {
                    String::from("wthr:0")
                } else {
                    let &h = self.weathers.get(row - 1)?;
                    alloc::format!("wthr:{h:08x}")
                }
            }
            PLAYER => match row {
                PLAYER_HEAL => String::from("player:heal"),
                PLAYER_INVINCIBLE => String::from("player:invincible"),
                PLAYER_AMMO => String::from("player:ammo"),
                PLAYER_STAMINA => String::from("player:stamina"),
                PLAYER_FOCUS => String::from("player:focus"),
                PLAYER_RUN => String::from("player:run"),
                PLAYER_BULLET => String::from("player:bullet"),
                PLAYER_FIRE => String::from("player:fire"),
                PLAYER_EXPLOSION => String::from("player:explosion"),
                PLAYER_FALL => String::from("player:fall"),
                PLAYER_RAGDOLL => String::from("player:ragdoll"),
                PLAYER_CHARACTER => String::from("sub:character"),
                PLAYER_RELATIONSHIP => String::from("sub:relationship"),
                PLAYER_CRIMINAL => String::from("sub:criminal"),
                PLAYER_NOCLIP => String::from("player:noclip"),
                _ => return None,
            },
            VEHICLE => match row {
                VEHICLE_REPAIR => String::from("vehicle:repair"),
                VEHICLE_FLIP => String::from("vehicle:flip"),
                VEHICLE_BOOST => String::from("vehicle:boost"),
                VEHICLE_INVINCIBLE => String::from("vehicle:invincible"),
                VEHICLE_ENGINE => String::from("vehicle:engine"),
                VEHICLE_POWER => String::from("vehicle:power"),
                _ => return None,
            },
            WORLD => match row {
                WORLD_TELEPORT => String::from("world:teleport"),
                1..=4 => alloc::format!("world:time:{}", TIMES[row - 1].1),
                WORLD_FREEZE => String::from("world:freeze"),
                WORLD_WEATHER => String::from("sub:weather"),
                WORLD_SLOW => String::from("world:slow"),
                WORLD_CLEAR => String::from("world:clear"),
                WORLD_SKIP_MISSION => String::from("world:skip_mission"),
                WORLD_SKIP_CHECKPOINT => String::from("world:skip_checkpoint"),
                WORLD_SKIP_CUTSCENE => String::from("world:skip_cutscene"),
                WORLD_NO_NPCS => String::from("world:no_npcs"),
                _ => return None,
            },
            MONEY => match row {
                MONEY_HUB_CASH => String::from("sub:money_cash"),
                MONEY_HUB_BANK => String::from("sub:money_bank"),
                _ => return None,
            },
            MONEY_CASH => {
                if let Some(&(_, a)) = POCKET_GIVE_AMOUNTS.get(row) {
                    alloc::format!("cash:add:{a}")
                } else if row == POCKET_ROW_MAX {
                    String::from("cash:max")
                } else if row == POCKET_ROW_AUTO {
                    String::from("cash:auto")
                } else if row >= POCKET_ROW_REMOVE && row < POCKET_ROW_CLEAR {
                    let &(_, a) = POCKET_REMOVE_AMOUNTS.get(row - POCKET_ROW_REMOVE)?;
                    alloc::format!("cash:sub:{a}")
                } else if row == POCKET_ROW_CLEAR {
                    String::from("cash:clear")
                } else {
                    return None;
                }
            }
            MONEY_BANK => {
                if let Some(&(_, a)) = BANK_ADD_AMOUNTS.get(row) {
                    alloc::format!("bank:add:{a}")
                } else if row == BANK_ROW_MAX {
                    String::from("bank:max")
                } else if row == BANK_ROW_AUTO {
                    String::from("bank:auto")
                } else if row >= BANK_ROW_REMOVE && row < BANK_ROW_RESET_100K {
                    let &(_, a) = BANK_REMOVE_AMOUNTS.get(row - BANK_ROW_REMOVE)?;
                    alloc::format!("bank:sub:{a}")
                } else if row == BANK_ROW_RESET_100K {
                    String::from("bank:reset_100k")
                } else {
                    return None;
                }
            }
            CHARACTER => {
                let clen = CHARACTERS.len();
                if row < clen {
                    alloc::format!("char:{row}")
                } else if row == clen {
                    String::from("char:restore")
                } else if row == clen + 1 {
                    String::from("char:strip")
                } else if row == clen + 2 {
                    String::from("char:put_back")
                } else if row == clen + 3 {
                    String::from("sub:clothes")
                } else if row == clen + 4 {
                    String::from("char:save_nearest")
                } else {
                    alloc::format!("char:person:{}", row - (clen + 5) + 1)
                }
            }
            RELATIONSHIP => alloc::format!("rel:{row}"),
            CRIMINAL => alloc::format!("crim:{row}"),
            p if cheats::Cheats::is_cheat_page(p) => {
                if let Some(sub_pid) = cheats::Cheats::sub_target(p, row) {
                    alloc::format!("sub:cheat:{sub_pid}")
                } else {
                    alloc::format!("cheat:{p}:{row}")
                }
            }
            _ => return None,
        };
        Some(favorites::FavEntry {
            key,
            label: String::from(favorites::strip_star(&r.label)),
        })
    }

    fn decorate_rows(&self, page_id: u32, rows: &mut [Row]) {
        for (idx, r) in rows.iter_mut().enumerate() {
            if let Some(entry) = self.fav_entry_for_row(page_id, idx, r) {
                if self.is_favorited(&entry.key) {
                    r.label = favorites::with_star(&r.label);
                }
            }
        }
    }

    fn decorate_page(&self, page: &mut Page) {
        self.decorate_rows(page.id, &mut page.rows);
    }

    fn push_page(&self, menu: &mut Menu, mut page: Page) {
        self.decorate_page(&mut page);
        menu.push(page);
    }

    fn static_target_for_key(key: &str) -> Option<(u32, usize)> {
        let clen = CHARACTERS.len();
        Some(match key {
            "main:fps" => (MAIN, cheats::MAIN_FPS),
            "main:unstuck" => (MAIN, cheats::MAIN_UNSTUCK),
            "main:block_input" => (MAIN, MAIN_BLOCK_INPUT),
            "sub:spawn_hub" => (MAIN, MAIN_SPAWN),
            "sub:player" => (MAIN, MAIN_PLAYER),
            "sub:vehicle" => (MAIN, MAIN_VEHICLE),
            "sub:weapons" => (MAIN, MAIN_WEAPONS),
            "sub:world" => (MAIN, MAIN_WORLD),
            "sub:money" => (MAIN, MAIN_MONEY),
            "sub:spawn_all" => (SPAWN_HUB, 0),
            "sub:spawn_types" => (SPAWN_HUB, 1),
            "sub:spawn_makes" => (SPAWN_HUB, 2),
            "sub:money_cash" => (MONEY, MONEY_HUB_CASH),
            "sub:money_bank" => (MONEY, MONEY_HUB_BANK),
            "sub:character" => (PLAYER, PLAYER_CHARACTER),
            "sub:relationship" => (PLAYER, PLAYER_RELATIONSHIP),
            "sub:criminal" => (PLAYER, PLAYER_CRIMINAL),
            "sub:weather" => (WORLD, WORLD_WEATHER),
            "sub:clothes" => (CHARACTER, clen + 3),
            "player:heal" => (PLAYER, PLAYER_HEAL),
            "player:invincible" => (PLAYER, PLAYER_INVINCIBLE),
            "player:ammo" => (PLAYER, PLAYER_AMMO),
            "player:stamina" => (PLAYER, PLAYER_STAMINA),
            "player:focus" => (PLAYER, PLAYER_FOCUS),
            "player:run" => (PLAYER, PLAYER_RUN),
            "player:bullet" => (PLAYER, PLAYER_BULLET),
            "player:fire" => (PLAYER, PLAYER_FIRE),
            "player:explosion" => (PLAYER, PLAYER_EXPLOSION),
            "player:fall" => (PLAYER, PLAYER_FALL),
            "player:ragdoll" => (PLAYER, PLAYER_RAGDOLL),
            "player:noclip" => (PLAYER, PLAYER_NOCLIP),
            "vehicle:repair" => (VEHICLE, VEHICLE_REPAIR),
            "vehicle:flip" => (VEHICLE, VEHICLE_FLIP),
            "vehicle:boost" => (VEHICLE, VEHICLE_BOOST),
            "vehicle:invincible" => (VEHICLE, VEHICLE_INVINCIBLE),
            "vehicle:engine" => (VEHICLE, VEHICLE_ENGINE),
            "vehicle:power" => (VEHICLE, VEHICLE_POWER),
            "world:teleport" => (WORLD, WORLD_TELEPORT),
            "world:time:8" => (WORLD, 1),
            "world:time:12" => (WORLD, 2),
            "world:time:19" => (WORLD, 3),
            "world:time:0" => (WORLD, 4),
            "world:freeze" => (WORLD, WORLD_FREEZE),
            "world:slow" => (WORLD, WORLD_SLOW),
            "world:clear" => (WORLD, WORLD_CLEAR),
            "world:skip_mission" => (WORLD, WORLD_SKIP_MISSION),
            "world:skip_checkpoint" => (WORLD, WORLD_SKIP_CHECKPOINT),
            "world:skip_cutscene" => (WORLD, WORLD_SKIP_CUTSCENE),
            "world:no_npcs" => (WORLD, WORLD_NO_NPCS),
            "cash:add:500" => (MONEY_CASH, 0),
            "cash:add:1000" => (MONEY_CASH, 1),
            "cash:add:5000" => (MONEY_CASH, 2),
            "cash:add:10000" => (MONEY_CASH, 3),
            "cash:max" => (MONEY_CASH, POCKET_ROW_MAX),
            "cash:auto" => (MONEY_CASH, POCKET_ROW_AUTO),
            "cash:sub:1000" => (MONEY_CASH, POCKET_ROW_REMOVE),
            "cash:sub:5000" => (MONEY_CASH, POCKET_ROW_REMOVE + 1),
            "cash:sub:10000" => (MONEY_CASH, POCKET_ROW_REMOVE + 2),
            "cash:clear" => (MONEY_CASH, POCKET_ROW_CLEAR),
            "bank:add:10000" => (MONEY_BANK, 0),
            "bank:add:100000" => (MONEY_BANK, 1),
            "bank:add:1000000" => (MONEY_BANK, 2),
            "bank:add:10000000" => (MONEY_BANK, 3),
            "bank:add:100000000" => (MONEY_BANK, 4),
            "bank:max" => (MONEY_BANK, BANK_ROW_MAX),
            "bank:auto" => (MONEY_BANK, BANK_ROW_AUTO),
            "bank:sub:10000" => (MONEY_BANK, BANK_ROW_REMOVE),
            "bank:sub:100000" => (MONEY_BANK, BANK_ROW_REMOVE + 1),
            "bank:sub:1000000" => (MONEY_BANK, BANK_ROW_REMOVE + 2),
            "bank:sub:10000000" => (MONEY_BANK, BANK_ROW_REMOVE + 3),
            "bank:reset_100k" => (MONEY_BANK, BANK_ROW_RESET_100K),
            "char:0" => (CHARACTER, 0),
            "char:1" => (CHARACTER, 1),
            "char:2" => (CHARACTER, 2),
            "char:restore" => (CHARACTER, clen),
            "char:strip" => (CHARACTER, clen + 1),
            "char:put_back" => (CHARACTER, clen + 2),
            "char:save_nearest" => (CHARACTER, clen + 4),
            _ => {
                if let Some(rest) = key.strip_prefix("rel:") {
                    return rest.parse::<usize>().ok().map(|r| (RELATIONSHIP, r));
                }
                if let Some(rest) = key.strip_prefix("crim:") {
                    return rest.parse::<usize>().ok().map(|r| (CRIMINAL, r));
                }
                return None;
            }
        })
    }

    fn resolve_favorite_row(&self, g: &Game<'_>, fav: &favorites::FavEntry) -> Row {
        let key = fav.key.as_str();
        let row = if key == "main:fps" {
            cheats::Cheats::fps_row()
        } else if key == "main:unstuck" {
            Row::action("脱离卡死").description("卡住无法移动时使用：清除当前任务、脱离卡住的载具并重置角色。")
        } else if key == "main:block_input" {
            let block = !matches!(g.store().get("block_game_input").as_deref(), Some("0" | "false" | "off"));
            Row::toggle("菜单屏蔽游戏操作", block)
                .description("开启后，操作修改器期间不会触发游戏内的移动、攻击、相机或车辆动作。")
        } else if let Some(pid_s) = key.strip_prefix("sub:cheat:") {
            let pid = pid_s.parse::<u32>().unwrap_or(cheats::STEALTH);
            let desc = cheats::Cheats::main_sub_desc(pid);
            let r = Row::submenu(cheats::Cheats::title(pid));
            if desc.is_empty() { r } else { r.description(desc) }
        } else if let Some(rest) = key.strip_prefix("cheat:") {
            if let Some((pid_s, row_s)) = rest.split_once(':') {
                if let (Ok(pid), Ok(r)) = (pid_s.parse::<u32>(), row_s.parse::<usize>()) {
                    self.cheats
                        .row_for_item(g, pid, r)
                        .unwrap_or_else(|| Row::action(fav.label.clone()))
                } else {
                    Row::action(fav.label.clone())
                }
            } else {
                Row::action(fav.label.clone())
            }
        } else if key.starts_with("vcat:") {
            Row::submenu(fav.label.clone()).detail("类型")
        } else if key.starts_with("vmake:") {
            Row::submenu(fav.label.clone()).detail("品牌")
        } else if key.starts_with("veh:") {
            Row::action(fav.label.clone()).detail("载具")
        } else if key.starts_with("wpn:") {
            Row::action(fav.label.clone()).detail("武器")
        } else if key.starts_with("wthr:") {
            Row::action(fav.label.clone()).detail("天气")
        } else if key.starts_with("char:person:") {
            Row::action(fav.label.clone()).detail("角色")
        } else if key == "sub:spawn_hub" {
            Row::submenu("刷出载具").description("按类型/品牌分类浏览，或通过拼音缩写/全称/英文搜索生成载具。")
        } else if key == "sub:spawn_all" {
            Row::submenu("搜索全部载具").description("支持中文拼音缩写、拼音全称或英文直接搜索全部载具。")
        } else if key == "sub:spawn_types" {
            Row::submenu("按载具类型分类").description("按跑车与超跑、肌肉车、轿车、SUV越野、摩托、飞机、船只等分类浏览。")
        } else if key == "sub:spawn_makes" {
            Row::submenu("按载具品牌分类").description("按载具制造商/品牌分组浏览（支持拼音搜索品牌名）。")
        } else if key == "sub:player" {
            Row::submenu("角色属性").description("生命、无敌、无限弹药、体力、移速、免疫、换角。")
        } else if key == "sub:vehicle" {
            Row::submenu("载具功能").description("修复、翻正、推进、载具无敌、引擎与动力。")
        } else if key == "sub:weapons" {
            Row::submenu("武器装备").description("选择并获取游戏内武器。")
        } else if key == "sub:world" {
            Row::submenu("世界控制").description("标记点传送、时间、天气、慢动作、跳任务。")
        } else if key == "sub:money" {
            Row::submenu("金钱管理").description("区分管理身上现金与 BuckMe 银行账户。")
        } else if key == "sub:money_cash" {
            let (cash, _) = self.read_cash_and_bank(g);
            Row::submenu("身上现金").detail(cash.map(fmt_money).unwrap_or_else(|| String::from("未知")))
        } else if key == "sub:money_bank" {
            let (_, bank) = self.read_cash_and_bank(g);
            Row::submenu("银行账户 (BuckMe)").detail(bank.map(fmt_money).unwrap_or_else(|| String::from("未知")))
        } else if key == "sub:character" {
            Row::submenu("角色换装").description("切换扮演其他角色或管理服饰。")
        } else if key == "sub:relationship" {
            Row::submenu("感情关系等级").description("锁定杰森与露西娅的感情亲密度等级 (1-4)。")
        } else if key == "sub:criminal" {
            Row::submenu("犯罪倾向状态").description("锁定杰森与露西娅的犯罪倾向风格 (1-4)。")
        } else if key == "sub:weather" {
            Row::submenu("天气控制")
        } else if key == "sub:clothes" {
            Row::submenu("逐件管理衣物").description("按名称列出当前穿戴的每一件服饰，选中即可脱下。")
        } else if let Some((page, idx)) = Self::static_target_for_key(key) {
            let live = match page {
                PLAYER => self.player_page(g).ok().and_then(|p| p.rows.into_iter().nth(idx)),
                VEHICLE => Self::vehicle_page(g).rows.into_iter().nth(idx),
                WORLD => self.world_page(g).rows.into_iter().nth(idx),
                MONEY_CASH => self.money_cash_page(g).rows.into_iter().nth(idx),
                MONEY_BANK => self.money_bank_page(g).rows.into_iter().nth(idx),
                CHARACTER => character_page(g).rows.into_iter().nth(idx),
                RELATIONSHIP => self.relationship_rows().into_iter().nth(idx),
                CRIMINAL => self.criminal_rows().into_iter().nth(idx),
                _ => None,
            };
            live.unwrap_or_else(|| Row::action(fav.label.clone()))
        } else {
            Row::action(fav.label.clone())
        };
        if row.description.is_empty() {
            row.description(FAV_HINT)
        } else {
            row
        }
    }

    fn favorites_page(&self, g: &Game<'_>) -> Page {
        if self.favorites.is_empty() {
            return Page::new(
                FAVORITES,
                "我的收藏",
                alloc::vec![Row::action("收藏夹为空").description(
                    "在任意菜单项上按 Tab / 小键盘* / 手柄 Y 即可收藏常用功能、子菜单、载具或武器（自动保存记忆）。",
                )],
            );
        }
        let rows: Vec<Row> = self
            .favorites
            .iter()
            .map(|fav| self.resolve_favorite_row(g, fav))
            .collect();
        Page::new(FAVORITES, alloc::format!("我的收藏 ({})", rows.len()), rows)
    }

    fn handle_favorite_toggle(&mut self, g: &Game<'_>, menu: &mut Menu, page: u32, row: usize) {
        self.ensure_favorites_loaded(g);
        if page == FAVORITES {
            if row < self.favorites.len() {
                let removed = self.favorites.remove(row);
                self.save_favorites(g);
                let new_page = self.favorites_page(g);
                if let Some(p) = menu.page_mut() {
                    p.title = new_page.title;
                    p.set_rows(new_page.rows);
                }
                self.sync_main_favorites_row(menu);
                say(g, &alloc::format!("已取消收藏: {}", removed.label));
            } else {
                say(g, "收藏夹为空：在其他菜单按 Tab / 小键盘* / 手柄 Y 收藏项目");
            }
            return;
        }
        let entry = menu
            .page()
            .and_then(|p| p.rows.get(row))
            .and_then(|r| self.fav_entry_for_row(page, row, r));
        let Some(entry) = entry else {
            say(g, "该项目暂不支持收藏");
            return;
        };
        if let Some(pos) = self.favorites.iter().position(|e| e.key == entry.key) {
            self.favorites.remove(pos);
            self.save_favorites(g);
            if let Some(p) = menu.page_mut() {
                if let Some(r) = p.rows.get_mut(row) {
                    r.label = String::from(favorites::strip_star(&r.label));
                }
            }
            self.sync_main_favorites_row(menu);
            say(g, &alloc::format!("已取消收藏: {}", entry.label));
        } else {
            self.favorites.push(entry.clone());
            self.save_favorites(g);
            if let Some(p) = menu.page_mut() {
                if let Some(r) = p.rows.get_mut(row) {
                    r.label = favorites::with_star(&r.label);
                }
            }
            self.sync_main_favorites_row(menu);
            say(g, &alloc::format!("已收藏: {}", entry.label));
        }
    }

    fn handle_favorite_event(
        &mut self,
        g: &Game<'_>,
        menu: &mut Menu,
        row: usize,
        toggled_on: Option<bool>,
    ) -> Result<()> {
        if self.favorites.is_empty() {
            say(g, "收藏夹为空：在其他菜单按 Tab / 小键盘* / 手柄 Y 收藏项目");
            return Ok(());
        }
        let Some(fav) = self.favorites.get(row).cloned() else {
            return Ok(());
        };
        let key = fav.key.as_str();
        if let Some(hex) = key.strip_prefix("veh:") {
            if let Ok(h) = u64::from_str_radix(hex, 16) {
                let model = Model::from_hash(h);
                g.after(0, move |g| spawn(g, model));
            }
            return Ok(());
        }
        if let Some(slug) = key.strip_prefix("vcat:") {
            if let Some(cat) = favorites::category_from_slug(slug) {
                if self.vehicles.is_empty() {
                    self.vehicles = g.vehicle_models();
                }
                self.spawn_scope = self
                    .vehicles
                    .iter()
                    .filter(|v| catalog::classify_vehicle(v) == cat)
                    .cloned()
                    .collect();
                let rows = self.list("");
                self.push_page(
                    menu,
                    Page::new(SPAWN, alloc::format!("类型: {}", cat.label()), rows).with_search(),
                );
            }
            return Ok(());
        }
        if let Some(make) = key.strip_prefix("vmake:") {
            if self.vehicles.is_empty() {
                self.vehicles = g.vehicle_models();
            }
            self.spawn_scope = self
                .vehicles
                .iter()
                .filter(|v| {
                    if make == "无品牌 / 其他" {
                        v.make.trim().is_empty()
                    } else {
                        v.make == make
                    }
                })
                .cloned()
                .collect();
            let rows = self.list("");
            self.push_page(
                menu,
                Page::new(SPAWN, alloc::format!("品牌: {make}"), rows).with_search(),
            );
            return Ok(());
        }
        if let Some(hex) = key.strip_prefix("wpn:") {
            if let Ok(h) = u32::from_str_radix(hex, 16) {
                g.player()?.give_weapon(Weapon::from_hash(h), MENU_AMMO)?;
                say(g, &alloc::format!("{}: 已发放 {MENU_AMMO} 发弹药", fav.label));
            }
            return Ok(());
        }
        if let Some(hex) = key.strip_prefix("wthr:") {
            if hex == "0" {
                g.clear_weather();
                say(g, "天气: 自然变化");
            } else if let Ok(h) = u32::from_str_radix(hex, 16) {
                g.set_weather(h)?;
                say(g, &alloc::format!("天气: {}", fav.label));
            }
            return Ok(());
        }
        if let Some(n_str) = key.strip_prefix("char:person:") {
            if let Ok(n) = n_str.parse::<usize>() {
                let Some((model, list)) = saved_person(g, n) else {
                    say(g, "未找到该已保存角色");
                    return Ok(());
                };
                g.after(0, move |g| {
                    g.set_player_model(model)?;
                    let name = alloc::format!("已保存角色 {n}");
                    say(g, &alloc::format!("已切换为 {name}"));
                    dress(g, &name, Some(list.clone()), true)
                });
            }
            return Ok(());
        }
        if let Some(pid_s) = key.strip_prefix("sub:cheat:") {
            if let Ok(pid) = pid_s.parse::<u32>() {
                let page = self.cheats.page(g, pid);
                self.push_page(menu, page);
            }
            return Ok(());
        }
        if let Some(rest) = key.strip_prefix("cheat:") {
            if let Some((pid_s, r_s)) = rest.split_once(':') {
                if let (Ok(pid), Ok(r)) = (pid_s.parse::<u32>(), r_s.parse::<usize>()) {
                    let ev = match toggled_on {
                        Some(on) => Event::Toggled { page: pid, row: r, on },
                        None => Event::Selected { page: pid, row: r },
                    };
                    let depth = menu.depth();
                    let _ = self.cheats.event(g, menu, &ev)?;
                    if menu.depth() > depth {
                        if let Some(p) = menu.page_mut() {
                            self.decorate_page(p);
                        }
                    }
                }
            }
            return Ok(());
        }
        if let Some((orig_page, orig_row)) = Self::static_target_for_key(key) {
            if orig_page == SPAWN_HUB && self.vehicles.is_empty() {
                self.vehicles = g.vehicle_models();
            }
            let ev = match toggled_on {
                Some(on) => Event::Toggled {
                    page: orig_page,
                    row: orig_row,
                    on,
                },
                None => Event::Selected {
                    page: orig_page,
                    row: orig_row,
                },
            };
            self.dispatch_event(g, menu, ev)?;
            if let Some(on) = toggled_on {
                if orig_page == MAIN && (orig_row == MAIN_BLOCK_INPUT || orig_row == cheats::MAIN_FPS) {
                    if let Some(main) = menu.page_at_mut(0) {
                        if main.id == MAIN {
                            if let Some(r) = main.rows.get_mut(orig_row) {
                                r.kind = zrox::menu::RowKind::Toggle(on);
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

impl MenuHandler for TrainerMenu {
    fn open(&mut self, g: &Game<'_>) -> Result<Page> {
        self.ensure_favorites_loaded(g);
        let block = !matches!(g.store().get("block_game_input").as_deref(), Some("0" | "false" | "off"));
        g.set_block_game_input_in_menu(block);
        let mut main = Page::new(
            MAIN,
            "Z-ROX",
            alloc::vec![
                Row::submenu("★ 我的收藏")
                    .detail(alloc::format!("{} 项", self.favorites.len()))
                    .description("快速访问已收藏的功能、子菜单、载具与武器。在任意菜单项上按 Tab / 小键盘* / 手柄 Y 收藏或移出。"),
                cheats::Cheats::fps_row(),
                Row::submenu("刷出载具").description("按类型/品牌分类浏览，或通过拼音缩写/全称/英文搜索生成载具。"),
                Row::submenu("角色属性").description("生命、无敌、无限弹药、体力、移速、免疫、换角。"),
                Row::submenu("载具功能").description("修复、翻正、推进、载具无敌、引擎与动力。"),
                Row::submenu("武器装备").description("选择并获取游戏内武器。"),
                Row::submenu("世界控制").description("标记点传送、时间、天气、慢动作、跳任务。"),
                Row::submenu("金钱管理").description("区分管理身上现金（上限 $20,000）与银行账户资金（上限 $999,999,999）。"),
            ]
            .into_iter()
            .chain(cheats::Cheats::main_rows())
            .chain([
                Row::toggle("菜单屏蔽游戏操作", block)
                    .description("开启后，操作修改器期间不会触发游戏内的移动、攻击、相机或车辆动作。"),
                Row::action("卸载 Z-ROX")
                    .description("关闭所有修改并停止修改器，之后可重新运行 Z-ROX.exe 加载新版本。"),
            ])
            .collect(),
        );
        self.decorate_page(&mut main);
        Ok(main)
    }

    fn event(&mut self, g: &Game<'_>, menu: &mut Menu, event: Event) -> Result<()> {
        self.ensure_favorites_loaded(g);
        self.dispatch_event(g, menu, event)
    }
}

impl TrainerMenu {
    fn dispatch_event(&mut self, g: &Game<'_>, menu: &mut Menu, event: Event) -> Result<()> {
        let on_off = |on: bool| if on { "开启" } else { "关闭" };
        match event {
            Event::Favorite { page, row } => {
                self.handle_favorite_toggle(g, menu, page, row);
                return Ok(());
            }
            Event::Selected { page: MAIN, row: MAIN_FAVORITES } => {
                menu.push(self.favorites_page(g));
                return Ok(());
            }
            Event::Selected { page: FAVORITES, row } => {
                return self.handle_favorite_event(g, menu, row, None);
            }
            Event::Toggled { page: FAVORITES, row, on } => {
                return self.handle_favorite_event(g, menu, row, Some(on));
            }
            _ => {}
        }
        if let Event::Selected { page: MAIN, row } = event {
            if (MAIN_CHEATS..MAIN_CHEATS_END).contains(&row) {
                let depth = menu.depth();
                self.cheats.open_from_main(g, menu, row - MAIN_CHEATS);
                if menu.depth() > depth {
                    if let Some(p) = menu.page_mut() {
                        self.decorate_page(p);
                    }
                }
                return Ok(());
            }
        }
        let depth_before = menu.depth();
        if self.cheats.event(g, menu, &event)? {
            if menu.depth() > depth_before {
                if let Some(p) = menu.page_mut() {
                    self.decorate_page(p);
                }
            }
            return Ok(());
        }
        match event {
            Event::Selected { page: MAIN, row: MAIN_SPAWN } => {
                if self.vehicles.is_empty() {
                    self.vehicles = g.vehicle_models();
                }
                let total = self.vehicles.len();
                let hub_rows = alloc::vec![
                    Row::submenu("搜索全部载具")
                        .detail(alloc::format!("{total} 辆"))
                        .description("支持中文拼音缩写（如 cws/glbz）、拼音全称或英文直接搜索全部载具。"),
                    Row::submenu("按载具类型分类")
                        .description("按跑车与超跑、肌肉车、轿车、SUV越野、摩托、飞机、船只、警用军用等类型浏览。"),
                    Row::submenu("按载具品牌分类")
                        .description("按载具制造商/品牌分组浏览（支持拼音搜索品牌名）。"),
                ];
                self.push_page(menu, Page::new(SPAWN_HUB, "刷出载具", hub_rows));
            }
            Event::Selected { page: SPAWN_HUB, row: 0 } => {
                if self.vehicles.is_empty() {
                    self.vehicles = g.vehicle_models();
                }
                self.spawn_scope = self.vehicles.clone();
                let rows = self.list("");
                self.push_page(menu, Page::new(SPAWN, "全部载具 (拼音/缩写/英文搜索)", rows).with_search());
            }
            Event::Selected { page: SPAWN_HUB, row: 1 } => {
                if self.vehicles.is_empty() {
                    self.vehicles = g.vehicle_models();
                }
                let groups = catalog::group_by_category(&self.vehicles);
                self.spawn_types = groups.iter().map(|(cat, _)| *cat).collect();
                let rows: Vec<Row> = groups
                    .into_iter()
                    .map(|(cat, items)| {
                        Row::submenu(cat.label())
                            .detail(alloc::format!("{} 辆", items.len()))
                            .description("进入该载具分类，支持在分类内继续拼音/英文筛选。")
                    })
                    .collect();
                self.push_page(menu, Page::new(SPAWN_TYPES, "按类型刷车", rows));
            }
            Event::Selected { page: SPAWN_HUB, row: 2 } => {
                if self.vehicles.is_empty() {
                    self.vehicles = g.vehicle_models();
                }
                let groups = catalog::group_by_make(&self.vehicles);
                self.spawn_makes_all = groups
                    .into_iter()
                    .map(|(make, items)| (make, items.len()))
                    .collect();
                let rows = self.list_makes("");
                self.push_page(menu, Page::new(SPAWN_MAKES, "按品牌刷车 (支持拼音搜索)", rows).with_search());
            }
            Event::Selected { page: SPAWN_TYPES, row } => {
                if let Some(&cat) = self.spawn_types.get(row) {
                    self.spawn_scope = self
                        .vehicles
                        .iter()
                        .filter(|v| catalog::classify_vehicle(v) == cat)
                        .cloned()
                        .collect();
                    let rows = self.list("");
                    self.push_page(menu, Page::new(SPAWN, alloc::format!("类型: {}", cat.label()), rows).with_search());
                }
            }
            Event::Search { page: SPAWN_MAKES, text } => {
                let mut rows = self.list_makes(&text);
                self.decorate_rows(SPAWN_MAKES, &mut rows);
                if let Some(page) = menu.page_mut() {
                    page.set_rows(rows);
                }
            }
            Event::Selected { page: SPAWN_MAKES, row } => {
                if let Some(make) = self.spawn_makes_listed.get(row).cloned() {
                    self.spawn_scope = self
                        .vehicles
                        .iter()
                        .filter(|v| {
                            if make == "无品牌 / 其他" {
                                v.make.trim().is_empty()
                            } else {
                                v.make == make
                            }
                        })
                        .cloned()
                        .collect();
                    let rows = self.list("");
                    self.push_page(menu, Page::new(SPAWN, alloc::format!("品牌: {make}"), rows).with_search());
                }
            }
            Event::Selected { page: MAIN, row: MAIN_PLAYER } => self.push_page(menu, self.player_page(g)?),
            Event::Selected { page: MAIN, row: MAIN_VEHICLE } => self.push_page(menu, Self::vehicle_page(g)),
            Event::Selected { page: MAIN, row: MAIN_WEAPONS } => {
                let me = g.player()?;
                let available: Vec<WeaponModel> = g
                    .weapons()
                    .into_iter()
                    .filter(|w| me.can_take_weapon(w.weapon).unwrap_or(false) || me.has_weapon(w.weapon).unwrap_or(false))
                    .collect();
                self.weapons = available.iter().map(|w| w.weapon).collect();
                let rows = available.iter().map(|w| Row::action(w.label()).detail(w.group.clone())).collect();
                self.push_page(menu, Page::new(WEAPONS, "武器装备", rows));
            }
            Event::Selected { page: MAIN, row: MAIN_WORLD } => self.push_page(menu, self.world_page(g)),
            Event::Selected { page: MAIN, row: MAIN_MONEY } => self.push_page(menu, self.money_page(g)),
            Event::Selected { page: MONEY, row: MONEY_HUB_CASH } => {
                self.push_page(menu, self.money_cash_page(g));
            }
            Event::Selected { page: MONEY, row: MONEY_HUB_BANK } => {
                self.push_page(menu, self.money_bank_page(g));
            }
            Event::Selected { page: MONEY_CASH, row } if row <= POCKET_ROW_MAX => {
                let amount = POCKET_GIVE_AMOUNTS
                    .get(row)
                    .map_or(zrox::wallet::POCKET_CASH_CAP as u32, |&(_, a)| a);
                match g.player()?.give_pocket_cash(amount) {
                    Ok(added) => say(g, &alloc::format!("身上现金 +{}", fmt_money(added as i64))),
                    Err(e) => report_wallet_err(g, e),
                }
            }
            Event::Selected { page: MONEY_CASH, row }
                if (POCKET_ROW_REMOVE..=POCKET_ROW_CLEAR).contains(&row) =>
            {
                let me = g.player()?;
                let amount = POCKET_REMOVE_AMOUNTS
                    .get(row - POCKET_ROW_REMOVE)
                    .map_or(u32::MAX, |&(_, a)| a);
                match me.take_pocket_cash(amount) {
                    Ok(0) => say(g, "身上钱包内没有可扣除的现金"),
                    Ok(taken) => say(g, &alloc::format!("身上现金 -{}", fmt_money(taken as i64))),
                    Err(e) => report_wallet_err(g, e),
                }
            }
            Event::Toggled { page: MONEY_CASH, row: POCKET_ROW_AUTO, on } => {
                if let Some(id) = self.auto_cash_task.take() {
                    g.cancel(id);
                }
                if on {
                    self.auto_cash_task = Some(g.every(AUTO_CASH_MS, |g| {
                        let _ = g.player().and_then(|p| p.give_pocket_cash(AUTO_POCKET_CASH));
                        Ok(Flow::Continue)
                    }));
                }
                say(g, &alloc::format!("自动补充身上现金: {}", on_off(on)));
            }
            Event::Selected { page: MONEY_BANK, row } if row < BANK_ADD_AMOUNTS.len() => {
                let (_, amount) = BANK_ADD_AMOUNTS[row];
                match g.player()?.add_bank(amount) {
                    Ok((before, after)) => {
                        let diff = (after - before).max(0);
                        say(
                            g,
                            &alloc::format!(
                                "银行存入 +{}，当前余额 {}",
                                fmt_money(diff),
                                fmt_money(after)
                            ),
                        );
                        self.refresh_bank_title_val(menu, after);
                    }
                    Err(e) => report_wallet_err(g, e),
                }
            }
            Event::Selected { page: MONEY_BANK, row: BANK_ROW_MAX } => {
                match g.player()?.set_bank(zrox::wallet::BANK_CAP) {
                    Ok((_, after)) => {
                        say(g, &alloc::format!("银行账户已设满：{}", fmt_money(after)));
                        self.refresh_bank_title_val(menu, after);
                    }
                    Err(e) => report_wallet_err(g, e),
                }
            }
            Event::Selected { page: MONEY_BANK, row }
                if (BANK_ROW_REMOVE..BANK_ROW_RESET_100K).contains(&row) =>
            {
                let (_, amount) = BANK_REMOVE_AMOUNTS[row - BANK_ROW_REMOVE];
                match g.player()?.take_bank(amount) {
                    Ok((before, after)) => {
                        let diff = (before - after).max(0);
                        if diff == 0 {
                            say(g, "银行账户内没有可扣除的存款");
                        } else {
                            say(
                                g,
                                &alloc::format!(
                                    "银行扣除 -{}，当前余额 {}",
                                    fmt_money(diff),
                                    fmt_money(after)
                                ),
                            );
                        }
                        self.refresh_bank_title_val(menu, after);
                    }
                    Err(e) => report_wallet_err(g, e),
                }
            }
            Event::Selected { page: MONEY_BANK, row: BANK_ROW_RESET_100K } => {
                match g.player()?.set_bank(100_000) {
                    Ok((_, after)) => {
                        say(g, &alloc::format!("银行账户已重置为 {}", fmt_money(after)));
                        self.refresh_bank_title_val(menu, after);
                    }
                    Err(e) => report_wallet_err(g, e),
                }
            }
            Event::Toggled { page: MONEY_BANK, row: BANK_ROW_AUTO, on } => {
                if let Some(id) = self.auto_bank_task.take() {
                    g.cancel(id);
                }
                if on {
                    self.auto_bank_task = Some(g.every(AUTO_CASH_MS, |g| {
                        let _ = g.player().and_then(|p| p.add_bank(AUTO_BANK_CASH));
                        Ok(Flow::Continue)
                    }));
                }
                say(g, &alloc::format!("自动刷银行存款: {}", on_off(on)));
            }
            Event::Toggled { page: MAIN, row: MAIN_BLOCK_INPUT, on } => {
                g.set_block_game_input_in_menu(on);
                let _ = g.store().set("block_game_input", if on { "1" } else { "0" });
                say(g, &alloc::format!("菜单屏蔽游戏操作: {}", on_off(on)));
            }
            Event::Selected { page: MAIN, row: MAIN_UNLOAD } => {
                say(g, "Z-ROX 已卸载");
                g.unload_mod();
            }
            Event::Selected { page: WORLD, row: WORLD_TELEPORT } => {
                g.player()?.teleport_to_waypoint()?;
                say(g, "已传送至地图标记点");
            }
            Event::Selected { page: WORLD, row } if (1..=TIMES.len()).contains(&row) => {
                let (name, hour) = TIMES[row - 1];
                g.set_clock(hour, 0)?;
                say(g, &alloc::format!("时间: {name} ({hour}:00)"));
            }
            Event::Toggled { page: WORLD, row: WORLD_FREEZE, on } => {
                g.freeze_clock(on);
                say(g, &alloc::format!("冻结时间: {}", on_off(on)));
            }
            Event::Toggled { page: WORLD, row: WORLD_SLOW, on } => {
                g.set_slow_motion(on.then_some(SLOW))?;
                say(g, &alloc::format!("慢动作模式: {}", on_off(on)));
            }
            Event::Selected { page: WORLD, row: WORLD_CLEAR } => {
                let (vehicles, people) = g.clear_area(CLEAR_RADIUS)?;
                say(g, &alloc::format!("已清除 {vehicles} 辆载具与 {people} 名行人"));
            }
            Event::Toggled { page: WORLD, row: WORLD_NO_NPCS, on } => {
                if let Some(id) = self.no_npcs_task.take() {
                    g.cancel(id);
                }
                self.no_npcs = on;
                let density = if on { Some(0.0) } else { None };
                g.set_traffic_density(density)?;
                g.set_parked_vehicle_density(density)?;
                if on {
                    let _ = g.clear_area(NO_NPCS_RADIUS);
                    self.no_npcs_task = Some(g.every(250, |g| {
                        let _ = g.set_traffic_density(Some(0.0));
                        let _ = g.set_parked_vehicle_density(Some(0.0));
                        let _ = g.clear_area(NO_NPCS_RADIUS);
                        Ok(Flow::Continue)
                    }));
                }
                say(g, &alloc::format!("清空全城 NPC: {}", on_off(on)));
            }
            Event::Selected { page: WORLD, row: WORLD_SKIP_MISSION } => {
                if g.skip_mission()? {
                    say(g, "正在跳过任务...");
                } else {
                    say(g, "当前没有可跳过的进行中任务");
                }
            }
            Event::Toggled { page: WORLD, row: WORLD_SKIP_CHECKPOINT, on } => {
                if let Some(id) = self.skip_task.take() {
                    g.cancel(id);
                }
                let applied = g.set_always_offer_skip_checkpoint(on)?;
                self.skip_checkpoint = on;
                if on {
                    self.skip_task = Some(g.every(2000, |g| {
                        let _ = g.set_always_offer_skip_checkpoint(true);
                        Ok(Flow::Continue)
                    }));
                    if applied {
                        say(g, "失败允许跳过检查点: 开启");
                    } else {
                        say(g, "失败允许跳过检查点: 开启（等待任务触发）");
                    }
                } else {
                    say(g, "失败允许跳过检查点: 关闭");
                }
            }
            Event::Selected { page: WORLD, row: WORLD_SKIP_CUTSCENE } => {
                if g.skip_cutscene()? {
                    say(g, "已跳过过场动画");
                } else {
                    say(g, "当前没有可跳过的过场动画");
                }
            }
            Event::Selected { page: WORLD, row: WORLD_WEATHER } => {
                // The named types: the rest are the game's regional and scripted variants.
                let types: alloc::vec::Vec<_> = g.weather_types().into_iter().filter(|&(_, name)| !name.is_empty()).collect();
                let held = g.held_weather();
                self.weathers = types.iter().map(|&(h, _)| h).collect();
                let mut rows = alloc::vec![Row::action("自然动态天气").description("恢复由游戏自身循环切换天气。")];
                rows.extend(types.iter().map(|&(h, name)| {
                    let label = if name.is_empty() { alloc::format!("{h:#010x}") } else { name.into() };
                    Row::action(label).detail(if held == Some(h) { "当前" } else { "" })
                }));
                self.push_page(menu, Page::new(WEATHER, "天气控制", rows));
            }
            Event::Selected { page: WEATHER, row: 0 } => {
                g.clear_weather();
                say(g, "天气: 自然变化");
            }
            Event::Selected { page: WEATHER, row } => {
                if let Some(&h) = self.weathers.get(row - 1) {
                    g.set_weather(h)?;
                    let name = menu.page().and_then(|p| p.rows.get(row)).map(|r| r.label.clone()).unwrap_or_default();
                    say(g, &alloc::format!("天气: {}", favorites::strip_star(&name)));
                }
            }
            Event::Selected { page: WEAPONS, row } => {
                if let Some(&w) = self.weapons.get(row) {
                    g.player()?.give_weapon(w, MENU_AMMO)?;
                    let name = menu.page().and_then(|p| p.rows.get(row)).map(|r| r.label.clone()).unwrap_or_default();
                    say(g, &alloc::format!("{}: 已发放 {MENU_AMMO} 发弹药", favorites::strip_star(&name)));
                }
            }
            Event::Selected { page: VEHICLE, row } => {
                let what = with_vehicle(g, |v| match row {
                    VEHICLE_REPAIR => v.repair().map(|_| "载具已修复"),
                    VEHICLE_FLIP => v.flip_upright().map(|_| "载具已翻正"),
                    VEHICLE_BOOST => v.boost(BOOST_SPEED).map(|_| "载具加速推进"),
                    _ => Ok(""),
                })?;
                say(g, what);
            }
            Event::Toggled { page: VEHICLE, row: VEHICLE_POWER, on } => {
                with_vehicle(g, |v| v.set_power_percent(if on { POWER_PERCENT } else { 0.0 }))?;
                say(g, &alloc::format!("增强动力: {}", on_off(on)));
            }
            Event::Toggled { page: VEHICLE, row: VEHICLE_ENGINE, on } => {
                with_vehicle(g, |v| v.set_engine_on(on, true, !on))?;
                say(g, &alloc::format!("引擎状态: {}", on_off(on)));
            }
            Event::Toggled { page: VEHICLE, row: VEHICLE_INVINCIBLE, on } => {
                with_vehicle(g, |v| v.set_invincible(on))?;
                say(g, &alloc::format!("载具无敌: {}", on_off(on)));
            }
            Event::Search { page: SPAWN, text } => {
                let mut rows = self.list(&text);
                self.decorate_rows(SPAWN, &mut rows);
                if let Some(page) = menu.page_mut() {
                    page.set_rows(rows);
                }
            }
            Event::Selected { page: SPAWN, row } => {
                if let Some(&model) = self.listed.get(row) {
                    // A timer step: if the model has to stream in first, it runs again until it is.
                    g.after(0, move |g| spawn(g, model));
                }
            }
            Event::Selected { page: PLAYER, row: PLAYER_CHARACTER } => self.push_page(menu, character_page(g)),
            Event::Selected { page: PLAYER, row: PLAYER_RELATIONSHIP } => {
                self.push_page(menu, Page::new(RELATIONSHIP, "感情关系等级", self.relationship_rows()));
            }
            Event::Selected { page: PLAYER, row: PLAYER_CRIMINAL } => {
                self.push_page(menu, Page::new(CRIMINAL, "犯罪倾向状态", self.criminal_rows()));
            }
            Event::Selected { page: RELATIONSHIP, row: 0 } => {
                if let Some(id) = self.relationship_task.take() {
                    g.cancel(id);
                }
                self.fixed_relationship = None;
                let mut rows = self.relationship_rows();
                self.decorate_rows(RELATIONSHIP, &mut rows);
                if let Some(page) = menu.page_mut() {
                    if page.id == RELATIONSHIP {
                        page.set_rows(rows);
                    }
                }
                say(g, "感情关系: 自然变化");
            }
            Event::Selected { page: RELATIONSHIP, row } => {
                if let Some(&level) = RelationshipLevel::ALL.get(row - 1) {
                    if let Some(id) = self.relationship_task.take() {
                        g.cancel(id);
                    }
                    g.set_relationship_level(level)?;
                    self.fixed_relationship = Some(level);
                    self.relationship_task = Some(g.every(2000, move |g| {
                        let _ = g.set_relationship_level(level);
                        Ok(Flow::Continue)
                    }));
                    let mut rows = self.relationship_rows();
                    self.decorate_rows(RELATIONSHIP, &mut rows);
                    if let Some(page) = menu.page_mut() {
                        if page.id == RELATIONSHIP {
                            page.set_rows(rows);
                        }
                    }
                    say(g, &alloc::format!("感情关系: {} (已锁定)", relationship_label(level)));
                }
            }
            Event::Selected { page: CRIMINAL, row: 0 } => {
                if let Some(id) = self.criminal_task.take() {
                    g.cancel(id);
                }
                self.fixed_criminal = None;
                let mut rows = self.criminal_rows();
                self.decorate_rows(CRIMINAL, &mut rows);
                if let Some(page) = menu.page_mut() {
                    if page.id == CRIMINAL {
                        page.set_rows(rows);
                    }
                }
                say(g, "犯罪倾向: 自然变化");
            }
            Event::Selected { page: CRIMINAL, row } => {
                if let Some(&status) = CriminalStatus::ALL.get(row - 1) {
                    if let Some(id) = self.criminal_task.take() {
                        g.cancel(id);
                    }
                    g.set_criminal_status(status)?;
                    self.fixed_criminal = Some(status);
                    self.criminal_task = Some(g.every(2000, move |g| {
                        let _ = g.set_criminal_status(status);
                        Ok(Flow::Continue)
                    }));
                    let mut rows = self.criminal_rows();
                    self.decorate_rows(CRIMINAL, &mut rows);
                    if let Some(page) = menu.page_mut() {
                        if page.id == CRIMINAL {
                            page.set_rows(rows);
                        }
                    }
                    say(g, &alloc::format!("犯罪倾向: {} (已锁定)", criminal_label(status)));
                }
            }
            Event::Selected { page: CHARACTER, row } if row == CHARACTERS.len() + 4 => {
                let (name, items) = save_nearest_person(g)?;
                say(g, &alloc::format!("已保存为 {name} (共 {items} 个外观项)"));
                let mut page = character_page(g);
                self.decorate_page(&mut page);
                if let Some(p) = menu.page_mut() {
                    if p.id == CHARACTER {
                        *p = page;
                    }
                }
            }
            Event::Selected { page: CHARACTER, row } if row >= CHARACTERS.len() + 5 => {
                let n = row - (CHARACTERS.len() + 5) + 1;
                let Some((model, list)) = saved_person(g, n) else { return Ok(()) };
                g.after(0, move |g| {
                    g.set_player_model(model)?;
                    let name = alloc::format!("已保存角色 {n}");
                    say(g, &alloc::format!("已切换为 {name}"));
                    dress(g, &name, Some(list.clone()), true)
                });
            }
            Event::Selected { page: CHARACTER, row } if row == CHARACTERS.len() + 1 => {
                let me = g.player()?;
                let clothes = worn_clothes(g, &*me)?;
                if clothes.is_empty() {
                    say(g, "当前没有可脱下的衣物");
                    return Ok(());
                }
                if self.clothes_before.is_none() {
                    self.clothes_before = zrox::appearance::Outfit::of(g, &*me).ok();
                }
                // One piece at a time: several taken off in the same frame can leave one on (the top
                // stayed). Each step takes off what is still on, until nothing is or 40 steps passed.
                let mut steps = 0;
                let mut tries: Vec<(u32, u32)> = Vec::new();
                g.every(250, move |g| {
                    steps += 1;
                    let me = g.player()?;
                    let left = worn_clothes(g, &*me)?;
                    let tried = |h: u32| tries.iter().find(|(t, _)| *t == h).map_or(0, |(_, n)| *n);
                    let Some((hash, name)) = left.iter().find(|(h, _)| tried(*h) < 3) else {
                        say(g, if left.is_empty() { "已脱掉全部衣物" } else { "已脱掉衣物（部分部件无法脱下）" });
                        return Ok(Flow::Stop);
                    };
                    match tries.iter_mut().find(|(t, _)| t == hash) {
                        Some((_, n)) => *n += 1,
                        None => tries.push((*hash, 1)),
                    }
                    let kind = g.item_info(zrox::Item::from_hash(*hash)).map_or(0, |i| i.kind);
                    zrox::log!("clothes: {name} is kind {kind:08x}");
                    if let Err(e) = me.take_off(*hash) {
                        zrox::log!("clothes: {name}: {e}");
                    } else {
                        zrox::log!("clothes: took off {name}");
                    }
                    Ok(if steps >= 40 { Flow::Stop } else { Flow::Continue })
                });
            }
            Event::Selected { page: CHARACTER, row } if row == CHARACTERS.len() + 2 => {
                let Some(outfit) = self.clothes_before.take() else {
                    say(g, "没有可穿回的衣物记录");
                    return Ok(());
                };
                let me = g.player()?;
                let r = outfit.apply(g, &*me, move |g, r| {
                    match &r {
                        Ok(()) => say(g, "已穿回原本衣物"),
                        Err(e) => say(g, &alloc::format!("穿回衣物失败: {e}")),
                    }
                    outfit.release(g);
                    Ok(())
                });
                if let Err(e) = r {
                    outfit.release(g);
                    return Err(e);
                }
            }
            Event::Selected { page: CHARACTER, row } if row == CHARACTERS.len() + 3 => {
                let page = self.clothes_page(g)?;
                menu.push(page);
            }
            Event::Selected { page: CLOTHES, row } if row >= self.clothes_named => {
                if let Some(&hash) = self.clothes_listed.get(row) {
                    self.part_selected = Some(hash);
                    menu.push(Page::new(
                        CLOTHES_PART,
                        "外观部件",
                        alloc::vec![
                            Row::action("脱下此部件").description("之后可通过“穿回原本衣物”还原。"),
                            Row::action("记住为衣物")
                                .description("标记为衣物，以后点击“脱掉全部衣物”时会自动脱下此部件。"),
                        ],
                    ));
                }
            }
            Event::Selected { page: CLOTHES_PART, row } => {
                let Some(hash) = self.part_selected else { return Ok(()) };
                let me = g.player()?;
                if row == 0 {
                    if self.clothes_before.is_none() {
                        self.clothes_before = zrox::appearance::Outfit::of(g, &*me).ok();
                    }
                    me.take_off(hash)?;
                    zrox::log!("clothes: took off part {hash:08x} (model {:016x})", me.model().map_or(0, |m| m.hash()));
                } else {
                    let mut list = learned_clothing(g);
                    if !list.contains(&hash) {
                        list.push(hash);
                        let text = list.iter().map(|h| alloc::format!("{h:08x}")).collect::<Vec<_>>().join(",");
                        g.store().set("clothing", text)?;
                    }
                    zrox::log!("clothes: part {hash:08x} remembered as clothing");
                    say(g, "已标记记住为衣物");
                }
                menu.pop();
                let page = self.clothes_page(g)?;
                if let Some(p) = menu.page_mut() {
                    *p = page;
                }
            }
            Event::Selected { page: CLOTHES, row } => {
                if let Some(&hash) = self.clothes_listed.get(row) {
                    let me = g.player()?;
                    if self.clothes_before.is_none() {
                        self.clothes_before = zrox::appearance::Outfit::of(g, &*me).ok();
                    }
                    me.take_off(hash)?;
                    zrox::log!("clothes: took off part {hash:08x} (model {:016x})", me.model().map_or(0, |m| m.hash()));
                    let page = self.clothes_page(g)?;
                    if let Some(p) = menu.page_mut() {
                        *p = page;
                    }
                }
            }
            Event::Selected { page: CHARACTER, row } => match CHARACTERS.get(row) {
                Some(&(name, model)) => {
                    // The model may need to stream in first: retried until it is.
                    g.after(0, move |g| {
                        let _ = learn_outfits(g);
                        g.set_player_model(model)?;
                        say(g, &alloc::format!("已切换角色: {name}"));
                        dress_switched(g, name, model)
                    });
                }
                None => {
                    g.restore_player_model()?;
                    say(g, "已还原自身角色");
                }
            },
            Event::Selected { page: PLAYER, row: PLAYER_HEAL } => {
                g.player()?.heal()?;
                say(g, "生命值已回满");
            }
            Event::Toggled { page: PLAYER, row: PLAYER_NOCLIP, on } => {
                if let Some(id) = self.noclip_task.take() {
                    g.cancel(id);
                }
                let me = g.player()?;
                if on {
                    if self.noclip_restore.is_none() {
                        self.noclip_restore = Some((me.is_invincible()?, me.can_ragdoll()?));
                    }
                    me.set_invincible(true)?;
                    me.set_can_ragdoll(false)?;
                    NOCLIP_ON.store(true, core::sync::atomic::Ordering::Relaxed);
                    let mut last = g.now_ms();
                    self.noclip_task = Some(g.every(1, move |g| {
                        let _ = noclip_step(g, &mut last);
                        Ok(Flow::Continue)
                    }));
                } else {
                    NOCLIP_ON.store(false, core::sync::atomic::Ordering::Relaxed);
                    if let Some((invincible, ragdoll)) = self.noclip_restore.take() {
                        me.set_invincible(invincible)?;
                        me.set_can_ragdoll(ragdoll)?;
                    }
                    let _ = me.set_velocity(Vec3::new(0.0, 0.0, 0.0));
                }
                say(g, &alloc::format!("穿墙飞行: {}", on_off(on)));
            }
            Event::Toggled { page: PLAYER, row, on } => {
                let me = g.player()?;
                let what = match row {
                    PLAYER_INVINCIBLE => me.set_invincible(on).map(|_| "角色无敌"),
                    PLAYER_AMMO => me.set_infinite_ammo(on).map(|_| "无限弹药"),
                    PLAYER_STAMINA => me.set_infinite_stamina(on).map(|_| "无限体力"),
                    PLAYER_FOCUS => g.set_infinite_focus(on).map(|_| "无限专注"),
                    PLAYER_RUN => me.set_run_speed(if on { FAST_RUN } else { 1.0 }).map(|_| "快速奔跑"),
                    PLAYER_BULLET => me.set_proof(DamageType::BULLET, on).map(|_| "防弹保护"),
                    PLAYER_FIRE => me.set_proof(DamageType::FIRE, on).map(|_| "防火保护"),
                    PLAYER_EXPLOSION => me.set_proof(DamageType::EXPLOSION, on).map(|_| "防爆保护"),
                    PLAYER_FALL => me.set_proof(DamageType::FALL, on).map(|_| "免疫摔伤"),
                    PLAYER_RAGDOLL => me.set_can_ragdoll(!on).map(|_| "关闭布娃娃物理"),
                    _ => return Ok(()),
                }?;
                say(g, &alloc::format!("{what}: {}", on_off(on)));
            }
            _ => {}
        }
        Ok(())
    }
}

/// The `vehicle` setting.
enum Choice {
    Hash(Model),
    Name(String),
}

/// The model of the nearest vehicle, or the first vehicle-cheat model this build knows when none
/// is near.
/// A 64-bit model hash, as `0x...` or decimal.
fn parse_hash(v: &str) -> Option<Model> {
    let v = v.trim();
    match v.strip_prefix("0x").or_else(|| v.strip_prefix("0X")) {
        Some(hex) => u64::from_str_radix(&hex.replace('_', ""), 16).ok(),
        None => v.parse::<u64>().ok(),
    }
    .map(Model::from_hash)
}

fn nearest_vehicle_model(g: &Game<'_>) -> Result<Model> {
    match g.nearest_vehicle(COPY_RADIUS_M) {
        Ok(v) => v.model(),
        Err(Error::NotFound) => vehicle::CHEAT_TABLE
            .into_iter()
            .find(|&m| g.request_model(m).is_ok())
            .ok_or(Error::NotFound),
        Err(e) => Err(e),
    }
}
