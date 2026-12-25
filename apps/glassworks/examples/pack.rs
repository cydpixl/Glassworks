//! Packs the four apps into payload.bin, which setup carries inside itself.
//!   cargo run --release --example pack -- cut=<folder> stow=<folder> reel=<folder> pulse=<folder>
//! Each folder holds what is installed; the version comes from Cargo.toml in the folder above it.
use std::io::Write;

fn main() {
    let (mut list, mut data) = (vec![], vec![]);
    for a in std::env::args().skip(1) {
        let (name, dir) = a.split_once('=').expect("name=folder");
        let toml = std::fs::read_to_string(format!("{dir}/../Cargo.toml")).expect("Cargo.toml above the folder");
        let version = toml.lines().find_map(|l| l.strip_prefix("version = \"")).and_then(|v| v.split('"').next()).expect("a version");
        let mut z = zstd::Encoder::new(vec![], 19).unwrap();
        z.include_checksum(true).unwrap();
        z.long_distance_matching(true).unwrap();
        let mut size = 0u64;
        let mut files: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().map(|f| f.path()).filter(|p| p.is_file() && p.extension().is_some_and(|e| e == "exe" || e == "dll" || e == "txt")).collect();
        files.sort();
        for f in files {
            let (n, b) = (f.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read(&f).unwrap());
            z.write_all(&(n.len() as u32).to_le_bytes()).unwrap();
            z.write_all(n.as_bytes()).unwrap();
            z.write_all(&(b.len() as u64).to_le_bytes()).unwrap();
            z.write_all(&b).unwrap();
            size += b.len() as u64;
        }
        let b = z.finish().unwrap();
        println!("{name} {version}: {} MB, packed {} MB", size >> 20, b.len() >> 20);
        list.push(serde_json::json!({ "name": name, "version": version, "size": size, "at": data.len(), "len": b.len() }));
        data.extend(b);
    }
    let head = serde_json::to_vec(&list).unwrap();
    let mut out = (head.len() as u32).to_le_bytes().to_vec();
    out.extend(head);
    out.extend(data);
    std::fs::write("payload.bin", out).unwrap();
}
