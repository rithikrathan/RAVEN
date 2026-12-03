//! Build script that compiles the React frontend in `web/` and embeds its output into `raven`.

use std::env;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

const WEB_WATCH_FILES: &[&str] = &[
    "index.html",
    "package.json",
    "package-lock.json",
    "postcss.config.js",
    "tsconfig.json",
    "tailwind.config.ts",
    "vite.config.ts",
];

fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    let manifest_dir =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    let web_dir = manifest_dir.join("web");
    let dist_dir = out_dir.join("web-dist");

    emit_web_rerun_hints(&web_dir);
    build_frontend(&web_dir, &dist_dir);
    generate_embedded_assets(&dist_dir, &out_dir.join("embedded_web.rs"));
}

fn emit_web_rerun_hints(web_dir: &Path) {
    for rel in WEB_WATCH_FILES {
        let path = web_dir.join(rel);
        if path.exists() {
            println!("cargo:rerun-if-changed={}", path.display());
        }
    }

    for dir_name in ["src", "public"] {
        let dir = web_dir.join(dir_name);
        if dir.is_dir() {
            emit_tree_rerun_hints(&dir);
        }
    }
}

fn emit_tree_rerun_hints(dir: &Path) {
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut entries = match fs::read_dir(dir) {
        Ok(rd) => rd
            .filter_map(Result::ok)
            .map(|e| e.path())
            .collect::<Vec<_>>(),
        Err(_) => return,
    };
    entries.sort();

    for path in entries {
        if path.is_dir() {
            emit_tree_rerun_hints(&path);
        } else {
            println!("cargo:rerun-if-changed={}", path.display());
        }
    }
}

fn build_frontend(web_dir: &Path, dist_dir: &Path) {
    if !web_dir.join("node_modules").is_dir() {
        panic!(
            "frontend dependencies missing at {}; run `npm --prefix web install` first",
            web_dir.join("node_modules").display()
        );
    }

    let status = Command::new("npm")
        .arg("--prefix")
        .arg(web_dir)
        .args(["run", "build", "--", "--outDir"])
        .arg(dist_dir)
        .arg("--emptyOutDir")
        .status()
        .expect("failed to execute `npm` to build frontend in `web/`");

    assert!(
        status.success(),
        "`npm --prefix web run build` failed with exit status {status}"
    );
}

fn generate_embedded_assets(dist_dir: &Path, out_file: &Path) {
    let mut files = Vec::new();
    collect_files(dist_dir, dist_dir, &mut files);
    files.sort_by(|a, b| a.0.cmp(&b.0));

    let file = File::create(out_file).expect("failed to create embedded_web.rs");
    let mut w = BufWriter::new(file);

    writeln!(
        w,
        "/// Look up a bundled frontend asset by URL path relative to `/`."
    )
    .unwrap();
    writeln!(
        w,
        "pub fn get(path: &str) -> Option<(&'static str, &'static [u8])> {{"
    )
    .unwrap();
    writeln!(w, "    match path {{").unwrap();

    for (rel, abs) in files {
        let mime = mime_for_path(&rel);
        let abs_str = abs.to_str().expect("non-UTF-8 path in web dist output");
        writeln!(
            w,
            "        {rel:?} => Some(({mime:?}, include_bytes!({abs_str:?}))),"
        )
        .unwrap();
    }

    writeln!(w, "        _ => None,").unwrap();
    writeln!(w, "    }}").unwrap();
    writeln!(w, "}}").unwrap();
}

fn collect_files(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) {
    let mut entries = fs::read_dir(dir)
        .expect("failed to read built web dist directory")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .collect::<Vec<_>>();
    entries.sort();

    for path in entries {
        if path.is_dir() {
            collect_files(root, &path, out);
        } else if path.is_file() {
            let rel = path
                .strip_prefix(root)
                .expect("asset path inside dist_dir")
                .to_string_lossy()
                .replace('\\', "/");
            out.push((rel, path));
        }
    }
}

fn mime_for_path(path: &str) -> &'static str {
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("");
    match ext {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "application/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "json" | "map" => "application/json",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}
