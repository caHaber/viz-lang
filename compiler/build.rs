//! Generate the same source fingerprints for the native binary and browser.
//! The build host, absolute source paths and target flags are deliberately
//! absent. Every imported library definition already has its own resolved ID.
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

fn add_source(digest: &mut Sha256, filename: &str) {
    let data = fs::read(filename).expect("read compiler input");
    digest.update((filename.len() as u64).to_le_bytes());
    digest.update(filename.as_bytes());
    digest.update((data.len() as u64).to_le_bytes());
    digest.update(data);
}

fn source_tree(root: &Path, files: &mut Vec<String>) {
    for entry in fs::read_dir(root).expect("read compiler directory") {
        let path = entry.expect("read compiler source entry").path();
        if path.is_dir() {
            source_tree(&path, files);
        } else if matches!(
            path.extension().and_then(|s| s.to_str()),
            Some("rs" | "wgsl")
        ) {
            files.push(path.to_str().expect("UTF-8 source path").replace('\\', "/"));
        }
    }
}

// Keep the proof-model and host-ABI IDs in the same format as hash(&str).
fn fingerprint(path: &str) -> String {
    let text = fs::read_to_string(path).expect("read fingerprint source");
    let serialized = serde_json::to_vec(&text).expect("serialize compiler source");
    format!("{:x}", Sha256::digest(serialized))
}

fn main() {
    for path in ["Cargo.toml", "build.rs", "src"] {
        println!("cargo:rerun-if-changed={path}");
    }
    let mut digest = Sha256::new();
    digest.update(b"viz-lang-checker-2\0");
    digest.update(env!("CARGO_PKG_VERSION").as_bytes());
    let mut files = vec!["Cargo.toml".into(), "build.rs".into()];
    source_tree(Path::new("src"), &mut files);
    files.sort();
    for file in files {
        add_source(&mut digest, &file);
    }
    println!("cargo:rustc-env=VIZ_LANG_CHECKER={:x}", digest.finalize());
    println!(
        "cargo:rustc-env=VIZ_LANG_PROOF_MODEL={}",
        fingerprint("src/prove.rs")
    );
    println!(
        "cargo:rustc-env=VIZ_LANG_WEBGPU_ABI={}",
        fingerprint("src/webgpu.rs")
    );
}
