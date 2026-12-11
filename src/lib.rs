pub mod cpu;
pub mod disc;
pub mod ext;
pub mod gz;
pub mod gzasm;
pub mod machine;
pub mod modern;
pub mod sound;
pub mod starwright;
pub mod via;
pub mod video;

pub const MOS_ROM: &[u8] = include_bytes!("../roms/os12.rom");
pub const BASIC_ROM: &[u8] = include_bytes!("../roms/basic2.rom");
