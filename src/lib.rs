pub mod cpu;
pub mod disc;
pub mod doomhost;
pub mod musplay;
pub mod rvgz;
pub mod ext;
pub mod gz;
pub mod gzasm;
pub mod gzfast;
pub mod machine;
pub mod modern;
pub mod sound;
pub mod starwright;
pub mod via;
pub mod video;

pub const MOS_ROM: &[u8] = include_bytes!("../roms/os12.rom");
pub const BASIC_ROM: &[u8] = include_bytes!("../roms/basic2.rom");
