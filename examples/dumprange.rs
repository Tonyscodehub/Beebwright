// Print the 65GZ bytes generated for a range of RISC-V addresses of an ELF (debugging aid)
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let elf = std::fs::read(&a[1]).unwrap();
    let lo = u32::from_str_radix(&a[2], 16).unwrap();
    let hi = u32::from_str_radix(&a[3], 16).unwrap();
    let img = beebwright::rvgz::translate(&elf).unwrap();
    let code = &img.segments.iter().find(|s| s.0 == beebwright::rvgz::CODE_BASE).unwrap().1;
    let table = &img.segments.iter().rev().find(|s| s.0 == img.text_base).unwrap().1;
    for addr in (lo..hi).step_by(4) {
        let i = ((addr - img.text_base) / 4) as usize;
        let s = img.starts[i] as usize;
        let e = img.starts.get(i + 1).map(|&v| v as usize).unwrap_or(s + 32);
        let entry = u32::from_le_bytes(table[i * 4..i * 4 + 4].try_into().unwrap()) - beebwright::rvgz::CODE_BASE;
        let bytes: Vec<String> = code[s..e].iter().map(|b| format!("{b:02X}")).collect();
        println!("{addr:08x} body@{s:06x} entry@{entry:06x}: {}", bytes.join(" "));
        if entry as usize != s {
            let st: Vec<String> = code[entry as usize..entry as usize + 24].iter().map(|b| format!("{b:02X}")).collect();
            println!("          stub: {}", st.join(" "));
        }
    }
}
