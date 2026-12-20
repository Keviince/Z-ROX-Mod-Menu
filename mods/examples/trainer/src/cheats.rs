//! The cheats of the Cheat Engine table a `.CT` file, as menu pages.
//!
//! The table drives the game through its script commands (called by hash); so does this module
//! (`Game::call_by_hash`), with the same arguments the table uses. Toggles that the game forgets
//! (a new ped, a new vehicle, a mission reload) are re-applied by one periodic pulse while any of
//! them is on.

use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};

use zrox::commands::{self, Args};
use zrox::menu::{Event, Menu, Page, Row};
use zrox::{Flow, Game, Result, ScriptHandle, TaskId, Vec3};

// ---- Script commands (hash -> signature, as the table calls them) ----
mod n {
    pub const IGNORE_ALL: u64 = 0x76DA47ADCB9CF589; // (ped, bool)
    pub const SET_VISIBLE: u64 = 0x37B27ED0E86B4B03; // (entity, bool)
    pub const POLICE_OFF: u64 = 0xBD98CF676638B3A1; // (bool)
    pub const NO_REPORTS: u64 = 0xD41C3E867A5D4652; // (bool)
    pub const LAW_INCIDENT_ID: u64 = 0xC6083B9EAAA46238; // (ped, 0, 0) -> i32
    pub const DELETE_INCIDENT: u64 = 0x9551F511A302F0F2; // (i32)
    pub const CLEAR_REGION_COOLDOWN: u64 = 0xA3DD97FFE6B3D281; // (ped, 0)
    pub const CLEAR_WITNESS: u64 = 0x26C0FED09E467C98; // (ped)
    pub const CLEAR_HEAT: u64 = 0x0E31A388B1913533; // (ped, 0)
    pub const REMOVE_SHOCKING: u64 = 0xD546F23B2B85E973; // (0)
    pub const REMOVE_TARGET: u64 = 0xC2735C01B8F8163D; // (ped, ped)
    pub const CLEAR_TASKS: u64 = 0xE9500D321E10C3ED; // (ped, bool)
    pub const CLEAR_TASKS_NOW: u64 = 0x8A0947B3918CD635; // (ped)
    pub const WANDER: u64 = 0xD8B095E444631F88; // (ped, f32, i32)
    pub const MAX_ARMOUR: u64 = 0x9B2B5774602469A3; // (ped, slot) -> f32
    pub const SET_ARMOUR: u64 = 0xD4074D363491668F; // (ped, f32, slot, 0)
    pub const MAX_UNDERWATER: u64 = 0xD7261ADD945BD73A; // (ped, f32)
    pub const UNDERWATER_BREATH: u64 = 0x16CA1E254AE061BD; // (0, f32)
    pub const CLEAR_BLOOD: u64 = 0x5A5BA7E8701DD98A;
    pub const CLEAR_DIRT: u64 = 0x597BAD5A9A7A26AA;
    pub const CLEAR_WET: u64 = 0x255BC181638DF889;
    pub const CLEAR_SWEAT: u64 = 0xEBD9415696ACCF5C;
    pub const GIVE_LOADOUT: u64 = 0x338DA2FB7665FB50; // (ped, hash, 0x066532DD)
    pub const CURRENT_WEAPON: u64 = 0x465FE2ABC5781BB4; // (ped, *u32, 0, 1) -> bool
    pub const WEAPON_DAMAGE: u64 = 0x8260873322470EBB; // (ped, weapon, f32)
    pub const NIGHT_VISION: u64 = 0x2F40D851A5AE175E; // (bool)
    pub const FIRST_PERSON: u64 = 0xF800DCFF50A3EC2B; // (bool)
    pub const STOP_SHAKE: u64 = 0x6F049A061F21BC2D; // (bool)
    pub const MOBILE_RADIO: u64 = 0x04D0F85B323D4C0B; // (ped, bool)
    pub const KNOCK_OFF: u64 = 0xE4B883B7859ACA96; // (ped, bool)
    pub const FUEL: u64 = 0xF8608BD96BB7A1E7; // (vehicle, f32)
    pub const HOTWIRE_1: u64 = 0xE0EF4FFB6A7C23C7; // (vehicle, 0)
    pub const HOTWIRE_2: u64 = 0xEF7185CF3B34C7C6; // (vehicle, 0)
    pub const DOOR_LOCK: u64 = 0xF8A2AA2669087595; // (vehicle, i32)
    pub const CHEAT_POWER: u64 = 0xAD41E5E73182066B; // (vehicle, f32)
    pub const LOCK_ON: u64 = 0x957CF746EDBF17A6; // (vehicle, bool)
    pub const EXPLODE_ON_CONTACT: u64 = 0x12821C6072CDCF5F; // (vehicle, bool)
    pub const GRAVITY: u64 = 0x588ADBCC60B33179; // (vehicle, bool)
    pub const UPGRADE: u64 = 0xF8D9720AB9633C40; // (vehicle, hash)
    pub const TYRES_CAN_BURST: u64 = 0xCAEF901A142F5B16; // (vehicle, bool)
    pub const TC_SET: u64 = 0xDF6B189FEBC2F881; // (hash)
    pub const TC_STRENGTH: u64 = 0x3AB3C0C80248B363; // (f32)
    pub const TC_CLEAR: u64 = 0x29CB6E04F1C0B50D; // ()
    pub const FOW_IS_REVEALED: u64 = 0x7F9AA9034D23A7FB; // (vec3, hash) -> bool
    pub const FOW_REVEAL: u64 = 0xA99134918CCB7BFD; // (vec3, hash)
    pub const REL_BETWEEN: u64 = 0xF1508EDE145A52C5; // (ped, ped) -> i32
    pub const SET_REL_GROUP: u64 = 0x7D62226D37F58B53; // (ped, hash)
    pub const GET_REL_GROUP: u64 = 0x9D26A0FB82422FB7; // (ped) -> hash
    pub const IN_COMBAT: u64 = 0x9959D871B7A60E03; // (ped, ped) -> bool
}

/// The relationship group "Ally": peds in it holster weapons and don't turn hostile.
const ALLY_GROUP: u32 = 0xA448_EF1C;
/// Ped config flags the table sets: footstep noise (inverted), combat, and "can't be knocked off".
const FLAG_FOOTSTEPS: u32 = 0x3D;
const FLAG_COMBAT: u32 = 0xB7;
const FLAG_SEATBELT: u32 = 0x453;
/// The 15 gang factions of the game (relationship group hashes).
const GANGS: [u32; 15] = [
    0x0072A73D, 0x2B2C5C38, 0x6548CAB1, 0xCC7D7358, 0x35ABD691, 0x8C74960F, 0x618CAA60, 0x471C5F65,
    0x701A77A4, 0x7BA5D029, 0x3578AAC7, 0xC43203B9, 0x36E7325F, 0x4BAD542C, 0x96C5C46C,
];
const LOADOUT_ARG: u32 = 0x0665_32DD;
const FOW_HASH: u32 = 0x3654_8962;
/// Fog-of-war cells: a 305 x 305 grid, 128 m apart, from -16384.
const FOW_COLUMNS: u32 = 305;
const FOW_CELLS: u32 = 0x16B59;
const FOW_STEP: f32 = 128.0;
const FOW_MIN: f32 = -16384.0;
const FOW_PER_TICK: u32 = 256;

// ---- Toggle ids ----
const IGNORE: u8 = 0;
const SILENT: u8 = 1;
const INVISIBLE: u8 = 2;
const POLICE_OFF: u8 = 3;
const NO_REPORTS: u8 = 4;
const FRIENDLY: u8 = 5;
const ARMOUR: u8 = 6;
const BREATH: u8 = 7;
const CARRY: u8 = 8;
const DAMAGE: u8 = 9;
const NO_SHAKE: u8 = 10;
const RADIO: u8 = 11;
const FIRST_PERSON: u8 = 12;
const SEATBELT: u8 = 13;
const FUEL: u8 = 14;
const HOTWIRE: u8 = 15;
const ANTILOCK: u8 = 16;
const TYRES: u8 = 17;
const REPAIR: u8 = 18;
const ACCEL: u8 = 19;
const NOGRAV: u8 = 20;
/// Toggles whose effect is set once and stays (no re-apply on the pulse).
const ONCE: u64 = 1 << CARRY | 1 << FIRST_PERSON;

static ON: AtomicU64 = AtomicU64::new(0);
static DAMAGE_X: AtomicU32 = AtomicU32::new(0x4120_0000); // 10.0
static ACCEL_X: AtomicU32 = AtomicU32::new(0x4000_0000); // 2.0
static VISION: AtomicU32 = AtomicU32::new(0);
/// The weapon whose damage the table last raised.
static DAMAGE_WEAPON: AtomicU32 = AtomicU32::new(0);
static REVEAL_AT: AtomicU32 = AtomicU32::new(0);
static REVEALING: AtomicU32 = AtomicU32::new(0);

/// Main-page rows this module adds: "First person view" and "Unstuck".
pub const MAIN_FPS: usize = 1;
pub const MAIN_UNSTUCK: usize = 8;

// ---- Pages ----
pub const STEALTH: u32 = 20;
pub const PLAYER2: u32 = 21;
pub const VEHICLE2: u32 = 22;
pub const WORLD2: u32 = 23;
pub const TELEPORT: u32 = 24;
pub const CODES: u32 = 25;
const WANTED: u32 = 26;
const LOADOUT: u32 = 27;
const DAMAGE_PAGE: u32 = 28;
const VISION_PAGE: u32 = 29;
const ACCEL_PAGE: u32 = 30;
const UPGRADE_PAGE: u32 = 31;
const HOUR_PAGE: u32 = 32;
const PRESET_PAGE: u32 = 33;

#[derive(Clone, Copy)]
enum Act {
    Waypoint,
    DropAggro,
    Resurrect,
    Clean,
    Lightning,
    RevealMap,
    Forward(f32),
    SavePosition,
    GoSaved,
    ShowCoords,
}

#[derive(Clone, Copy)]
enum Item {
    Toggle(u8, &'static str, &'static str),
    Action(Act, &'static str, &'static str),
    Sub(u32, &'static str, &'static str),
}

const STEALTH_ITEMS: &[Item] = &[
    Item::Toggle(IGNORE, "所有人无视我", "潜行模式：无人会对你的行为作出反应。"),
    Item::Action(Act::DropAggro, "立即清除仇恨", "清除通缉、目击者、警戒值，并安抚附近敌对人员。"),
    Item::Toggle(FRIENDLY, "帮派全友好", "所有 15 个帮派势力都会对你保持友好。"),
    Item::Toggle(SILENT, "静音脚步", "行走和奔跑不会发出脚步声。"),
    Item::Toggle(INVISIBLE, "隐身模式", "其他角色无法看见你。"),
    Item::Toggle(POLICE_OFF, "关闭警方派遣", "不再向你的位置派遣警力。"),
    Item::Toggle(NO_REPORTS, "无犯罪举报", "你的犯罪行为不会被举报。"),
    Item::Sub(WANTED, "设置通缉等级", "选择 0 至 6 星通缉等级。"),
];
const PLAYER2_ITEMS: &[Item] = &[
    Item::Action(Act::Resurrect, "原地复活", "若角色已死亡则立即复活。"),
    Item::Toggle(ARMOUR, "无限护甲", "所有已穿戴护甲槽位始终保持满值。"),
    Item::Toggle(BREATH, "无限水下呼吸", "水下氧气永远不会耗尽。"),
    Item::Toggle(CARRY, "全武器携带", "解除武器携带槽位数量限制。"),
    Item::Action(Act::Clean, "清洁角色", "清除身上的血迹、污垢、水渍与汗迹。"),
    Item::Sub(LOADOUT, "预设武器套装", "一键装备成套武器配置。"),
    Item::Toggle(DAMAGE, "武器伤害倍率", "提高当前手持武器的伤害输出。"),
    Item::Sub(DAMAGE_PAGE, "设置伤害倍率", "可选 2 倍至 100 倍伤害。"),
    Item::Sub(VISION_PAGE, "视觉模式", "切换夜视仪与全亮视野模式。"),
    Item::Toggle(NO_SHAKE, "关闭镜头晃动", "禁用爆炸或受击引起的镜头震动。"),
    Item::Toggle(RADIO, "随身电台", "步行状态下也能收听车载电台。"),
];
const VEHICLE2_ITEMS: &[Item] = &[
    Item::Toggle(SEATBELT, "安全带", "撞车不飞出车外，骑车不会被撞落。"),
    Item::Toggle(FUEL, "无限燃油", "油箱始终保持满油状态。"),
    Item::Toggle(HOTWIRE, "自动解锁并点火", "进入任意载具时自动解锁车门并免钥匙启动。"),
    Item::Toggle(ANTILOCK, "防导弹锁定与防撞爆", "导弹无法锁定当前载具，碰撞不会直接爆炸。"),
    Item::Toggle(TYRES, "防弹轮胎", "载具轮胎不会被击穿或爆胎。"),
    Item::Toggle(REPAIR, "自动修复载具", "载具受损时自动实时修复。"),
    Item::Toggle(ACCEL, "加速度倍率", "大幅提升载具引擎加速性能。"),
    Item::Sub(ACCEL_PAGE, "设置加速倍率", "可选 1.5 倍至 10 倍加速。"),
    Item::Toggle(NOGRAV, "载具无重力", "关闭当前载具重力，使其悬浮漂浮。"),
    Item::Sub(UPGRADE_PAGE, "安装载具改装", "安装氮气加速、防弹车窗与深色车膜。"),
];
const WORLD2_ITEMS: &[Item] = &[
    Item::Sub(HOUR_PAGE, "设置具体时间", "精确选择 00:00 至 23:00 的整点时间。"),
    Item::Action(Act::Lightning, "触发闪电", "立即在天空中强制触发一次闪电。"),
    Item::Action(Act::RevealMap, "显示全地图", "清除整个地图的战争迷雾（需等待几秒）。"),
];
const TELEPORT_ITEMS: &[Item] = &[
    Item::Action(Act::Waypoint, "传送至地图标记点", "将角色（或连同当前载具一起）传送至地图路径标记点。"),
    Item::Action(Act::Forward(5.0), "向前传送 5 米", "步行时向前传送角色；驾驶时连车带人一起向前传送。"),
    Item::Action(Act::Forward(10.0), "向前传送 10 米", "步行时向前传送角色；驾驶时连车带人一起向前传送。"),
    Item::Action(Act::Forward(25.0), "向前传送 25 米", "步行时向前传送角色；驾驶时连车带人一起向前传送。"),
    Item::Action(Act::Forward(50.0), "向前传送 50 米", "步行时向前传送角色；驾驶时连车带人一起向前传送。"),
    Item::Action(Act::SavePosition, "保存当前位置", ""),
    Item::Action(Act::GoSaved, "传送至已保存位置", "步行或驾驶载具时均可连同载具一起传送。"),
    Item::Action(Act::ShowCoords, "显示当前坐标", "在屏幕显示当前所在三维坐标。"),
    Item::Sub(PRESET_PAGE, "预设传送地点", "安全屋、市区街区与著名地标（支持连车一起传送）。"),
];

const WANTED_LEVELS: [&str; 7] = ["0 星 (清除通缉)", "1 星", "2 星", "3 星", "4 星", "5 星", "6 星"];
const LOADOUTS: [(&str, u32); 12] = [
    ("SWAT 战术套装 (3 把武器)", 0xF2B974F6),
    ("NOOSE 突击套装", 0x224DB8CC),
    ("NOOSE 狙击套装", 0x4B3C2FFD),
    ("NOOSE 霰弹套装", 0x3D3FB981),
    ("NOOSE 冲锋枪套装", 0x19DA9F71),
    ("重型轻机枪套装", 0x2D58B65E),
    ("重型狙击套装", 0x3EEA59B1),
    ("RPG 与步枪套装", 0x4153E663),
    ("RPG 火箭筒小队套装", 0x232CF73F),
    ("紧凑型榴弹发射器", 0x070D745D),
    ("军用步枪套装 (2 把武器)", 0xF53D963E),
    ("街头近战套装", 0x1A0BF2D0),
];
const DAMAGES: [(&str, f32); 5] =
    [("2 倍伤害", 2.0), ("5 倍伤害", 5.0), ("10 倍伤害 (默认)", 10.0), ("50 倍 (一击必杀)", 50.0), ("100 倍 (最大)", 100.0)];
const VISIONS: [&str; 5] =
    ["关闭", "战术夜视滤镜", "夜视仪级滤镜", "全亮视野 (+2 EV)", "原生夜视模式"];
const VISION_HASHES: [u32; 3] = [0x8655EAC1, 0x8074D52B, 0x44219129];
const ACCELS: [(&str, f32); 5] =
    [("1.5 倍 (温和)", 1.5), ("2 倍 (默认)", 2.0), ("3 倍 (强劲)", 3.0), ("5 倍 (极速)", 5.0), ("10 倍 (最大)", 10.0)];
const UPGRADES: [(&str, u32); 4] = [
    ("氮气加速套件 A", 0x1B6F6504),
    ("氮气加速套件 B", 0x587B20F4),
    ("防弹车窗", 0xB8F23806),
    ("全黑防窥车窗贴膜", 0xA4BAA01B),
];
const PRESETS: [(&str, [f32; 3]); 25] = [
    ("杰森小屋 (Key Lento)", [-2349.55, -5535.81, 7.1]),
    ("海湾公寓 (罪恶都市)", [-383.37, 1343.63, 5.45]),
    ("佩嘉西顶层公寓", [-12.13, -913.2, 185.37]),
    ("佩嘉西屋顶健身房", [-9.59, -952.46, 198.38]),
    ("星光汽车旅馆 (凯利县)", [-5339.51, 3505.03, 67.0]),
    ("沃森湾安全屋", [-4581.84, -2945.18, 2.4]),
    ("Y 酒店 (海景海滩)", [1960.78, 1572.1, 4.5]),
    ("罪恶都市 - 市中心", [-914.2, 90.51, 2.9]),
    ("罪恶海滩 / 海景海滩", [1916.43, 575.27, 3.5]),
    ("海星岛 (Starfish Island)", [590.47, 520.64, 3.0]),
    ("小古巴 (Little Cuba)", [-1211.92, -262.74, 14.9]),
    ("罪恶都市国际机场 (VCIA)", [-2336.67, -764.08, 10.1]),
    ("盖尔霍恩港 - 市中心", [-6359.52, 3589.42, 8.0]),
    ("安布罗西亚 - 镇中心", [-3297.92, 4247.76, 31.5]),
    ("卡拉加山峰 (280 米)", [-4252.31, 6547.13, 279.87]),
    ("莱昂尼达州立监狱", [-5140.81, 1631.15, 26.06]),
    ("罪恶都市赌场", [-107.99, 3137.2, 3.0]),
    ("NINE1NINE 夜总会", [-668.68, 473.12, 4.5]),
    ("国家海岸警卫队基地", [-7542.88, 2011.48, 2.9]),
    ("IAA 秘密基地", [-5707.83, -1637.76, 5.3]),
    ("总统地堡", [131.6, 5293.23, 3.45]),
    ("水下研究设施", [-8783.44, -6748.31, -33.6]),
    ("菲尔的武装国度", [-1790.53, -2473.66, 5.1]),
    ("喷漆修车店 (市中心)", [-631.64, -254.33, 3.7]),
    ("肌肉沙滩海滨健身房", [2016.78, 404.53, 4.8]),
];
const KEYPADS: [(&str, &str); 21] = [
    ("Blanc & Giroux 珠宝店", "1632"),
    ("布莱恩的仓库", "7700"),
    ("布莱恩租房密码锁", "0420"),
    ("Burg 设施 #1", "80085"),
    ("当铺 (Casa de Empeno)", "1680"),
    ("Covgari 门锁", "0502"),
    ("跨城警局停车场", "5270"),
    ("Donovan 银行", "0104"),
    ("海景海滩全福银行", "9283"),
    ("ICEGEM 珠宝店", "2532"),
    ("科瓦尔斯基 (Kowalski)", "1282"),
    ("La Perle 笔记本线索", "92665"),
    ("南希家车库 (Nancy)", "6156"),
    ("理查森珠宝店", "6815"),
    ("Rococo Rich 门店", "5853"),
    ("Roval 珠宝店", "7256"),
    ("ShoreFront 安布罗西亚", "7468"),
    ("ShoreFront 市中心", "3101"),
    ("ShoreFront 海景海滩", "0161"),
    ("Skala 门店", "2407"),
    ("泰森·科瓦尔斯基保险箱", "7869"),
];

// ---- Calling the game ----

fn call(g: &Game<'_>, hash: u64, a: &Args, slots: u32) -> Option<commands::Results> {
    // SAFETY: every call site passes the arguments the table passes for that command.
    unsafe { g.call_by_hash(hash, a, slots) }
}

fn me(g: &Game<'_>) -> Option<ScriptHandle> {
    let h = commands::player_ped(g);
    (!h.is_none()).then_some(h)
}

fn my_vehicle(g: &Game<'_>) -> Option<ScriptHandle> {
    g.player().ok()?.vehicle().ok()??.handle().ok()
}

fn ped_bool(g: &Game<'_>, hash: u64, v: bool) {
    if let Some(h) = me(g) {
        let mut a = Args::new();
        a.handle(h).bool(v);
        call(g, hash, &a, 0);
    }
}

fn ped_only(g: &Game<'_>, hash: u64) {
    if let Some(h) = me(g) {
        let mut a = Args::new();
        a.handle(h);
        call(g, hash, &a, 0);
    }
}

fn veh_bool(g: &Game<'_>, hash: u64, v: bool) {
    if let Some(h) = my_vehicle(g) {
        let mut a = Args::new();
        a.handle(h).bool(v);
        call(g, hash, &a, 0);
    }
}

fn veh_f32(g: &Game<'_>, hash: u64, v: f32) {
    if let Some(h) = my_vehicle(g) {
        let mut a = Args::new();
        a.handle(h).f32(v);
        call(g, hash, &a, 0);
    }
}

fn flag(g: &Game<'_>, f: u32, on: bool) {
    if let Ok(p) = g.player() {
        let _ = p.set_config_flag(f, on);
    }
}

fn is_on(id: u8) -> bool {
    ON.load(Relaxed) & (1 << id) != 0
}

/// Applies (or lifts) one toggle's effect.
fn apply(g: &Game<'_>, id: u8, on: bool) {
    match id {
        IGNORE => ped_bool(g, n::IGNORE_ALL, on),
        SILENT => flag(g, FLAG_FOOTSTEPS, !on),
        INVISIBLE => ped_bool(g, n::SET_VISIBLE, !on),
        POLICE_OFF => {
            let mut a = Args::new();
            a.bool(on);
            call(g, n::POLICE_OFF, &a, 0);
        }
        NO_REPORTS => {
            let mut a = Args::new();
            a.bool(on);
            call(g, n::NO_REPORTS, &a, 0);
        }
        FRIENDLY => {
            if on {
                befriend_gangs(g);
            }
        }
        ARMOUR => {
            if on {
                fill_armour(g);
            }
        }
        BREATH => {
            if let Some(h) = me(g) {
                let mut a = Args::new();
                a.handle(h).f32(if on { 99999.0 } else { -1.0 });
                call(g, n::MAX_UNDERWATER, &a, 0);
                if on {
                    let mut a = Args::new();
                    a.u64(0).f32(100.0);
                    call(g, n::UNDERWATER_BREATH, &a, 0);
                }
            }
        }
        CARRY => {
            if let Ok(p) = g.player() {
                let _ = p.set_weapon_slot_limit(!on);
            }
        }
        DAMAGE => damage_weapon(g, on),
        NO_SHAKE => {
            let mut a = Args::new();
            a.bool(on);
            call(g, n::STOP_SHAKE, &a, 0);
        }
        RADIO => ped_bool(g, n::MOBILE_RADIO, on),
        FIRST_PERSON => {
            let mut a = Args::new();
            a.bool(on);
            call(g, n::FIRST_PERSON, &a, 0);
        }
        SEATBELT => {
            flag(g, FLAG_SEATBELT, on);
            ped_bool(g, n::KNOCK_OFF, on);
        }
        FUEL => {
            if on {
                veh_f32(g, n::FUEL, 1.0);
            }
        }
        HOTWIRE => {
            if on {
                if let Some(h) = my_vehicle(g) {
                    for hash in [n::HOTWIRE_1, n::HOTWIRE_2] {
                        let mut a = Args::new();
                        a.handle(h).bool(false);
                        call(g, hash, &a, 0);
                    }
                    let mut a = Args::new();
                    a.handle(h).i32(1);
                    call(g, n::DOOR_LOCK, &a, 0);
                }
            }
        }
        ANTILOCK => {
            veh_bool(g, n::LOCK_ON, !on);
            veh_bool(g, n::EXPLODE_ON_CONTACT, !on);
        }
        TYRES => veh_bool(g, n::TYRES_CAN_BURST, !on),
        REPAIR => {
            if on {
                if let Ok(p) = g.player() {
                    if let Ok(Some(v)) = p.vehicle() {
                        let _ = v.repair();
                    }
                }
            }
        }
        ACCEL => veh_f32(g, n::CHEAT_POWER, if on { f32::from_bits(ACCEL_X.load(Relaxed)) } else { 1.0 }),
        NOGRAV => veh_bool(g, n::GRAVITY, !on),
        _ => {}
    }
}

/// The current weapon's damage: raised while on; put back when the weapon changes or it is off.
fn damage_weapon(g: &Game<'_>, on: bool) {
    let Some(h) = me(g) else { return };
    let set = |w: u32, x: f32| {
        let mut a = Args::new();
        a.handle(h).u32(w).f32(x);
        call(g, n::WEAPON_DAMAGE, &a, 0);
    };
    let last = DAMAGE_WEAPON.load(Relaxed);
    if !on {
        if last != 0 {
            set(last, 1.0);
            DAMAGE_WEAPON.store(0, Relaxed);
        }
        return;
    }
    let mut w: u32 = 0;
    let mut a = Args::new();
    a.handle(h).ptr(&mut w as *mut u32).u64(0).u64(1);
    if call(g, n::CURRENT_WEAPON, &a, 1).is_none() {
        return;
    }
    if last != 0 && last != w {
        set(last, 1.0);
    }
    if w != 0 {
        let x = f32::from_bits(DAMAGE_X.load(Relaxed)).clamp(1.0, 100.0);
        set(w, x);
        DAMAGE_WEAPON.store(w, Relaxed);
    }
}

fn fill_armour(g: &Game<'_>) {
    let Some(h) = me(g) else { return };
    for slot in 0..6u32 {
        let mut a = Args::new();
        a.handle(h).u32(slot);
        let Some(r) = call(g, n::MAX_ARMOUR, &a, 1) else { return };
        let max = r.f32();
        if max != 0.0 {
            let mut a = Args::new();
            a.handle(h).f32(max).u32(slot).u64(0);
            call(g, n::SET_ARMOUR, &a, 0);
        }
    }
}

/// People of the gang factions near you are put in the Ally group and stop fighting.
fn befriend_gangs(g: &Game<'_>) {
    let Ok(peds) = g.nearby_peds(150.0) else { return };
    for p in peds {
        let Ok(h) = p.handle() else { continue };
        let mut a = Args::new();
        a.handle(h);
        let Some(r) = call(g, n::GET_REL_GROUP, &a, 1) else { return };
        if GANGS.contains(&r.u32()) {
            let _ = p.set_config_flag(FLAG_COMBAT, false);
            let mut a = Args::new();
            a.handle(h).u32(ALLY_GROUP);
            call(g, n::SET_REL_GROUP, &a, 0);
        }
    }
}

/// Clears the law, witnesses, heat and shocking events, then calms hostile people within 90 m.
fn drop_aggro(g: &Game<'_>) -> Result<()> {
    let Some(h) = me(g) else { return Ok(()) };
    let _ = g.player()?.clear_wanted_level();
    let mut a = Args::new();
    a.handle(h).u64(0).u64(0);
    if let Some(r) = call(g, n::LAW_INCIDENT_ID, &a, 1) {
        let id = r.i32();
        if id >= 0 {
            let mut a = Args::new();
            a.i32(id);
            call(g, n::DELETE_INCIDENT, &a, 0);
        }
    }
    let mut a = Args::new();
    a.handle(h).u64(0);
    call(g, n::CLEAR_REGION_COOLDOWN, &a, 0);
    ped_only(g, n::CLEAR_WITNESS);
    let mut a = Args::new();
    a.handle(h).u64(0);
    call(g, n::CLEAR_HEAT, &a, 0);
    let mut a = Args::new();
    a.u64(0);
    call(g, n::REMOVE_SHOCKING, &a, 0);

    for p in g.nearby_peds(90.0)? {
        if p.death_state().map_or(true, |d| d.is_dead()) {
            continue;
        }
        let Ok(o) = p.handle() else { continue };
        if o == h {
            continue;
        }
        let mut a = Args::new();
        a.handle(o).handle(h);
        let hostile = call(g, n::REL_BETWEEN, &a, 1).map_or(false, |r| r.i32() >= 3);
        let fighting = call(g, n::IN_COMBAT, &a, 1).map_or(false, |r| r.bool());
        if !(hostile || fighting) {
            continue;
        }
        let _ = p.set_config_flag(FLAG_COMBAT, false);
        let mut a = Args::new();
        a.handle(o).u32(ALLY_GROUP);
        call(g, n::SET_REL_GROUP, &a, 0);
        let mut a = Args::new();
        a.handle(o).handle(h);
        call(g, n::REMOVE_TARGET, &a, 0);
        if p.vehicle().ok().flatten().is_some() {
            let mut a = Args::new();
            a.handle(o).bool(false);
            call(g, n::CLEAR_TASKS, &a, 0);
        } else {
            let mut a = Args::new();
            a.handle(o);
            call(g, n::CLEAR_TASKS_NOW, &a, 0);
            let mut a = Args::new();
            a.handle(o).f32(10.0).u64(10);
            call(g, n::WANDER, &a, 0);
        }
    }
    Ok(())
}

/// Frees a player who can't move: stops every task, leaves (and removes) a vehicle that holds
/// them, gives back their own model, movement and balance, and sets them down a little higher.
/// After a vehicle spawn: the same release as "Unstuck", but the vehicle and the player's
/// character are kept.
pub fn unstuck_after_spawn(g: &Game<'_>) -> Result<()> {
    let me = g.player()?;
    ped_only(g, n::CLEAR_TASKS_NOW);
    let _ = me.set_can_ragdoll(true);
    let _ = me.set_velocity(Vec3::new(0.0, 0.0, 0.0));
    Ok(())
}

/// Frees the player after `PED_INTO_VEHICLE` refused to seat them (for example a trailer,
/// train car, or other vehicle without a usable driver seat). Even when seating fails,
/// `PED_INTO_VEHICLE` can stall the ped's tasks or leave them colliding with the spawned
/// vehicle, so we clear tasks, restore ragdoll/velocity, and nudge the ped slightly upward
/// when still on foot while keeping the spawned vehicle intact.
pub fn unstuck_after_failed_seat(g: &Game<'_>) -> Result<()> {
    let me = g.player()?;
    ped_only(g, n::CLEAR_TASKS_NOW);
    let _ = me.set_can_ragdoll(true);
    let _ = me.set_velocity(Vec3::new(0.0, 0.0, 0.0));
    if me.vehicle().ok().flatten().is_none() {
        if let Ok(pos) = me.position() {
            let _ = me.teleport(Vec3::new(pos.x, pos.y, pos.z + 0.5));
        }
    }
    Ok(())
}

fn unstuck(g: &Game<'_>) -> Result<()> {
    if g.player_model_changed() {
        let _ = g.restore_player_model();
    }
    let me = g.player()?;
    let in_car = me.vehicle().ok().flatten();
    ped_only(g, n::CLEAR_TASKS_NOW);
    let _ = me.set_can_ragdoll(true);
    let _ = me.set_velocity(Vec3::new(0.0, 0.0, 0.0));
    if let Some(v) = in_car {
        // Still held by it after the tasks are cleared: remove the vehicle.
        let pos = me.position()?;
        let _ = me.teleport(Vec3::new(pos.x, pos.y, pos.z + 1.0));
        if me.vehicle().ok().flatten().is_some() {
            let _ = v.delete();
        }
    } else {
        let pos = me.position()?;
        let _ = me.teleport(Vec3::new(pos.x, pos.y, pos.z + 0.5));
    }
    say(g, "已脱离卡死");
    Ok(())
}

fn clean(g: &Game<'_>) {
    for hash in [n::CLEAR_BLOOD, n::CLEAR_DIRT, n::CLEAR_WET, n::CLEAR_SWEAT] {
        ped_only(g, hash);
    }
}

fn set_vision(g: &Game<'_>, mode: u32) {
    VISION.store(mode, Relaxed);
    let mut a = Args::new();
    a.bool(mode == 4);
    call(g, n::NIGHT_VISION, &a, 0);
    match mode {
        1..=3 => {
            let mut a = Args::new();
            a.u32(VISION_HASHES[mode as usize - 1]);
            call(g, n::TC_SET, &a, 0);
            let mut a = Args::new();
            a.f32(1.0);
            call(g, n::TC_STRENGTH, &a, 0);
        }
        _ => {
            call(g, n::TC_CLEAR, &Args::new(), 0);
        }
    }
}

/// One slice of the fog-of-war reveal.
fn reveal_step(g: &Game<'_>) -> Flow {
    let mut i = REVEAL_AT.load(Relaxed);
    let end = (i + FOW_PER_TICK).min(FOW_CELLS);
    while i < end {
        let x = (i % FOW_COLUMNS) as f32 * FOW_STEP + FOW_MIN;
        let y = (i / FOW_COLUMNS) as f32 * FOW_STEP + FOW_MIN;
        let at = Vec3::new(x, y, 0.0);
        let mut a = Args::new();
        a.vec3(at).u32(FOW_HASH);
        let seen = call(g, n::FOW_IS_REVEALED, &a, 1).map_or(true, |r| r.bool());
        if !seen {
            call(g, n::FOW_REVEAL, &a, 0);
        }
        i += 1;
    }
    REVEAL_AT.store(i, Relaxed);
    if i >= FOW_CELLS {
        REVEALING.store(0, Relaxed);
        let _ = g.notify("全地图迷雾已清除");
        Flow::Stop
    } else {
        Flow::Continue
    }
}

// ---- The menu side ----

/// The state of the table's cheats in the menu.
#[derive(Default)]
pub struct Cheats {
    pulse: Option<TaskId>,
    saved: Option<Vec3>,
}

fn say(g: &Game<'_>, msg: &str) {
    zrox::log!("{msg}");
    let _ = g.notify(msg);
}

impl Cheats {
    /// The first row of the main page.
    pub fn fps_row() -> Row {
        Row::toggle("第一人称视角", is_on(FIRST_PERSON)).description("强制切换为第一人称视角。")
    }

    /// The rows this module adds to the main page, in order (after the trainer's own).
    pub fn main_rows() -> Vec<Row> {
        alloc::vec![
            Row::action("脱离卡死").description("卡住无法移动时使用：清除当前任务、脱离卡住的载具并重置角色。"),
            Row::submenu("潜行与通缉").description("全员无视、关闭警方派遣、帮派友好、设置通缉等级。"),
            Row::submenu("角色增强").description("无限护甲、无限屏气、武器套装、伤害倍率、视觉与镜头。"),
            Row::submenu("载具增强").description("无限油量、自动点火、防爆胎、加速倍率、无重力、载具改装。"),
            Row::submenu("世界增强").description("设置具体时间、触发闪电、显示全地图。"),
            Row::submenu("快捷传送").description("向前传送、保存位置、预设地点传送。"),
            Row::submenu("保险箱密码表").description("各处密码锁与保险箱密码速查。"),
        ]
    }

    /// Main page rows added by `main_rows`: the page each opens.
    const MAIN_PAGES: [u32; 6] = [STEALTH, PLAYER2, VEHICLE2, WORLD2, TELEPORT, CODES];

    /// Opens the page for the main-page row `offset` (0 = first of `main_rows`).
    pub fn open_from_main(&mut self, g: &Game<'_>, menu: &mut Menu, offset: usize) {
        if let Some(&page) = Self::MAIN_PAGES.get(offset) {
            menu.push(self.page(g, page));
        }
    }

    fn items(page: u32) -> Option<&'static [Item]> {
        match page {
            STEALTH => Some(STEALTH_ITEMS),
            PLAYER2 => Some(PLAYER2_ITEMS),
            VEHICLE2 => Some(VEHICLE2_ITEMS),
            WORLD2 => Some(WORLD2_ITEMS),
            TELEPORT => Some(TELEPORT_ITEMS),
            _ => None,
        }
    }

    pub fn is_cheat_page(page: u32) -> bool {
        (STEALTH..=PRESET_PAGE).contains(&page)
    }

    pub fn sub_target(page: u32, row: usize) -> Option<u32> {
        match Self::items(page).and_then(|i| i.get(row)) {
            Some(&Item::Sub(next, _, _)) => Some(next),
            _ => None,
        }
    }

    pub fn row_for_item(&self, g: &Game<'_>, page: u32, row: usize) -> Option<Row> {
        self.page(g, page).rows.into_iter().nth(row)
    }

    pub fn main_sub_desc(page: u32) -> &'static str {
        match page {
            STEALTH => "全员无视、关闭警方派遣、帮派友好、设置通缉等级。",
            PLAYER2 => "无限护甲、无限屏气、武器套装、伤害倍率、视觉与镜头。",
            VEHICLE2 => "无限油量、自动点火、防爆胎、加速倍率、无重力、载具改装。",
            WORLD2 => "设置具体时间、触发闪电、显示全地图。",
            TELEPORT => "向前传送、保存位置、预设地点传送。",
            CODES => "各处密码锁与保险箱密码速查。",
            _ => "",
        }
    }

    pub fn title(page: u32) -> &'static str {
        match page {
            STEALTH => "潜行与通缉",
            PLAYER2 => "角色增强",
            VEHICLE2 => "载具增强",
            WORLD2 => "世界增强",
            TELEPORT => "快捷传送",
            CODES => "保险箱密码表",
            WANTED => "通缉等级",
            LOADOUT => "武器套装",
            DAMAGE_PAGE => "伤害倍率",
            VISION_PAGE => "视觉模式",
            ACCEL_PAGE => "加速倍率",
            UPGRADE_PAGE => "载具改装",
            HOUR_PAGE => "设置时间",
            _ => "预设地点",
        }
    }

    pub fn page(&self, _g: &Game<'_>, page: u32) -> Page {
        let rows: Vec<Row> = match Self::items(page) {
            Some(items) => items
                .iter()
                .map(|it| match *it {
                    Item::Toggle(id, name, d) => Row::toggle(name, is_on(id)).description(d),
                    Item::Action(_, name, d) => Row::action(name).description(d),
                    Item::Sub(_, name, d) => Row::submenu(name).description(d),
                })
                .collect(),
            None => match page {
                CODES => KEYPADS.iter().map(|(n, c)| Row::action(*n).detail(*c)).collect(),
                WANTED => WANTED_LEVELS.iter().map(|n| Row::action(*n)).collect(),
                LOADOUT => LOADOUTS.iter().map(|(n, _)| Row::action(*n)).collect(),
                DAMAGE_PAGE => DAMAGES.iter().map(|(n, _)| Row::action(*n)).collect(),
                VISION_PAGE => VISIONS.iter().map(|n| Row::action(*n)).collect(),
                ACCEL_PAGE => ACCELS.iter().map(|(n, _)| Row::action(*n)).collect(),
                UPGRADE_PAGE => UPGRADES.iter().map(|(n, _)| Row::action(*n)).collect(),
                HOUR_PAGE => (0..24u32).map(|h| Row::action(alloc::format!("{h:02}:00"))).collect(),
                _ => PRESETS.iter().map(|(n, _)| Row::action(*n)).collect(),
            },
        };
        Page::new(page, Self::title(page), rows)
    }

    /// Handles an event of this module's pages; `Ok(true)` if it was one.
    pub fn event(&mut self, g: &Game<'_>, menu: &mut Menu, event: &Event) -> Result<bool> {
        match *event {
            Event::Selected { page: 0, row: MAIN_UNSTUCK } => {
                unstuck(g)?;
                Ok(true)
            }
            Event::Toggled { page: 0, row: MAIN_FPS, on } => {
                self.set(g, FIRST_PERSON, on);
                say(g, &alloc::format!("第一人称视角: {}", if on { "开启" } else { "关闭" }));
                Ok(true)
            }
            Event::Toggled { page, row, on } => {
                let Some(Item::Toggle(id, name, _)) = Self::items(page).and_then(|i| i.get(row)).copied() else {
                    return Ok(false);
                };
                self.set(g, id, on);
                say(g, &alloc::format!("{name}: {}", if on { "开启" } else { "关闭" }));
                Ok(true)
            }
            Event::Selected { page, row } => {
                if let Some(items) = Self::items(page) {
                    match items.get(row).copied() {
                        Some(Item::Sub(next, _, _)) => menu.push(self.page(g, next)),
                        Some(Item::Action(act, _, _)) => self.act(g, act)?,
                        _ => {}
                    }
                    return Ok(true);
                }
                self.choose(g, page, row)
            }
            _ => Ok(false),
        }
    }

    /// A pick on one of the choice pages.
    fn choose(&mut self, g: &Game<'_>, page: u32, row: usize) -> Result<bool> {
        match page {
            WANTED => {
                let me = g.player()?;
                if row == 0 {
                    me.clear_wanted_level()?;
                } else {
                    me.set_wanted_level(row as u32)?;
                }
                let got = me.wanted_level()?;
                if got as usize == row {
                    say(g, &alloc::format!("通缉等级: {}", WANTED_LEVELS[row.min(6)]));
                } else {
                    say(g, &alloc::format!("通缉等级: 请求 {row} 星，游戏实际应用 {got} 星"));
                }
            }
            LOADOUT => {
                if let (Some(h), Some(&(name, hash))) = (me(g), LOADOUTS.get(row)) {
                    let mut a = Args::new();
                    a.handle(h).u32(hash).u32(LOADOUT_ARG);
                    call(g, n::GIVE_LOADOUT, &a, 0);
                    say(g, name);
                }
            }
            DAMAGE_PAGE => {
                if let Some(&(name, x)) = DAMAGES.get(row) {
                    DAMAGE_X.store(x.to_bits(), Relaxed);
                    if is_on(DAMAGE) {
                        damage_weapon(g, true);
                    }
                    say(g, name);
                }
            }
            VISION_PAGE => {
                if row < VISIONS.len() {
                    set_vision(g, row as u32);
                    say(g, VISIONS[row]);
                }
            }
            ACCEL_PAGE => {
                if let Some(&(name, x)) = ACCELS.get(row) {
                    ACCEL_X.store(x.to_bits(), Relaxed);
                    if is_on(ACCEL) {
                        apply(g, ACCEL, true);
                    }
                    say(g, name);
                }
            }
            UPGRADE_PAGE => {
                if let (Some(v), Some(&(name, hash))) = (my_vehicle(g), UPGRADES.get(row)) {
                    let mut a = Args::new();
                    a.handle(v).u32(hash);
                    call(g, n::UPGRADE, &a, 0);
                    say(g, name);
                } else {
                    say(g, "你当前不在载具内");
                }
            }
            HOUR_PAGE => {
                g.set_clock(row as u32, 0)?;
                say(g, &alloc::format!("时间已设为: {row:02}:00"));
            }
            PRESET_PAGE => {
                if let Some(&(name, [x, y, z])) = PRESETS.get(row) {
                    g.player()?.teleport_with_vehicle(Vec3::new(x, y, z))?;
                    say(g, &alloc::format!("已传送至: {name}"));
                }
            }
            CODES => {}
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn act(&mut self, g: &Game<'_>, act: Act) -> Result<()> {
        match act {
            Act::Waypoint => {
                g.player()?.teleport_to_waypoint()?;
                say(g, "已传送至地图标记点");
            }
            Act::DropAggro => {
                drop_aggro(g)?;
                say(g, "已清除仇恨与通缉");
            }
            Act::Resurrect => {
                g.player()?.resurrect()?;
                say(g, "已复活");
            }
            Act::Clean => {
                clean(g);
                say(g, "角色已清洁");
            }
            Act::Lightning => g.lightning_flash(),
            Act::RevealMap => {
                if REVEALING.swap(1, Relaxed) == 0 {
                    REVEAL_AT.store(0, Relaxed);
                    say(g, "正在清除全图迷雾...");
                    g.every(100, |g| Ok(reveal_step(g)));
                }
            }
            Act::Forward(m) => {
                let me = g.player()?;
                if let Some(v) = me.vehicle()? {
                    let basis = v.basis()?;
                    let to = v.position()? + basis[1] * m + Vec3::new(0.0, 0.0, 0.25);
                    me.teleport_with_vehicle(to)?;
                } else {
                    me.teleport(me.ahead(m)?)?;
                }
            }
            Act::SavePosition => {
                let me = g.player()?;
                let p = match me.vehicle()? {
                    Some(v) => v.position()?,
                    None => me.position()?,
                };
                self.saved = Some(p);
                say(g, &alloc::format!("已保存坐标: {:.1} {:.1} {:.1}", p.x, p.y, p.z));
            }
            Act::GoSaved => match self.saved {
                Some(p) => {
                    g.player()?.teleport_with_vehicle(p)?;
                    say(g, "已传送至已保存位置");
                }
                None => say(g, "尚未保存任何位置"),
            },
            Act::ShowCoords => {
                let p = g.player()?.position()?;
                let s: String = alloc::format!("当前坐标 X {:.1}  Y {:.1}  Z {:.1}", p.x, p.y, p.z);
                say(g, &s);
            }
        }
        Ok(())
    }

    /// Turns one toggle on or off and keeps the pulse running while any is on.
    fn set(&mut self, g: &Game<'_>, id: u8, on: bool) {
        if on {
            ON.fetch_or(1 << id, Relaxed);
        } else {
            ON.fetch_and(!(1 << id), Relaxed);
        }
        apply(g, id, on);
        let any = ON.load(Relaxed) & !ONCE != 0;
        match (any, self.pulse) {
            (true, None) => {
                self.pulse = Some(g.every(500, |g| {
                    pulse(g);
                    Ok(Flow::Continue)
                }));
            }
            (false, Some(id)) => {
                g.cancel(id);
                self.pulse = None;
            }
            _ => {}
        }
    }
}

/// Re-applies every toggle that is on (the game drops these on a new ped, a new vehicle, a reload).
fn pulse(g: &Game<'_>) {
    let on = ON.load(Relaxed);
    for id in 0..=NOGRAV {
        if on & (1 << id) != 0 && ONCE & (1 << id) == 0 {
            apply(g, id, true);
        }
    }
}

/// Unload: lift everything that is on.
pub fn unload(g: &Game<'_>) {
    let on = ON.swap(0, Relaxed);
    for id in 0..=NOGRAV {
        if on & (1 << id) != 0 {
            apply(g, id, false);
        }
    }
    if VISION.swap(0, Relaxed) != 0 {
        set_vision(g, 0);
    }
}
