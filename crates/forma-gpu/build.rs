fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    #[cfg(target_os = "windows")]
    compile_shaders();
}

#[cfg(target_os = "windows")]
fn compile_shaders() {
    use std::fs;
    use std::io::Write;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let src_dir = manifest_dir.join("src");
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());

    let shaders: &[(&str, &str, &str)] = &[
        ("AETHER_CS", "aether.hlsl", "main"),
        ("KAWASE_DOWN_CS", "dual_kawase.hlsl", "down"),
        ("KAWASE_UP_CS", "dual_kawase.hlsl", "up"),
        ("LATENT_CS", "latent_backdrop.hlsl", "main"),
        ("FLUTED_CS", "fluted_glass.hlsl", "main"),
        ("CINEMA_CS", "cinema_bokeh.hlsl", "main"),
        ("CHROME_CS", "liquid_chrome.hlsl", "main"),
        ("FILM_CS", "rain_stage.hlsl", "film_cs"),
        ("RAIN_VS", "rain_stage.hlsl", "rain_vs"),
        ("RAIN_PS", "rain_stage.hlsl", "rain_ps"),
        ("NEBBIA_CS", "nebbia_glass.hlsl", "main"),
        ("OIL_VS", "oil_stage.hlsl", "oil_vs"),
        ("OIL_PS", "oil_stage.hlsl", "oil_ps"),
        ("REEL_VS", "reels/stage.hlsl", "stage_vs"),
        ("ATLAS_PS", "atlas.hlsl", "atlas_ps"),
        ("SURFACE_PS", "surface.hlsl", "surface_ps"),
        ("PORCELAIN_PS", "porcelain.hlsl", "porcelain_ps"),
        ("PORTICO_PS", "reels/portico.hlsl", "stage_ps"),
        ("SLEEVE_PS", "reels/sleeve.hlsl", "stage_ps"),
        ("MAD_PS", "reels/mad.hlsl", "stage_ps"),
        #[cfg(feature = "mad-studies")]
        ("STUDIES_PS", "reels/studies.hlsl", "stage_ps"),
        ("COAST_PS", "reels/coast.hlsl", "stage_ps"),
        #[cfg(feature = "cinema-preview")]
        ("ORBIT_PS", "reels/constellation.hlsl", "stage_ps"),
        #[cfg(feature = "cinema-preview")]
        ("JOURNAL_PS", "reels/journal.hlsl", "stage_ps"),
        // Keep procedural variants for missing art or a failed texture upload.
        #[cfg(feature = "cinema-preview")]
        ("COAST_CINEMA_PS", "reels/coast.hlsl", "stage_ps"),
        #[cfg(feature = "cinema-preview")]
        ("PORTICO_CINEMA_PS", "reels/portico.hlsl", "stage_ps"),
    ];

    for (_, file, _) in shaders {
        println!("cargo:rerun-if-changed={}", src_dir.join(file).display());
    }
    let fxc = find_fxc();
    let rs_path = out_dir.join("shaders_bytes.rs");
    let mut rs = fs::File::create(&rs_path).expect("create shaders_bytes.rs");

    #[cfg(feature = "cinema-preview")]
    {
        let art_dir = manifest_dir.join("art");
        println!("cargo:rerun-if-changed={}", art_dir.display());
        for (film, files) in [
            ("coast", &["coast-0.png", "coast-1.png", "coast-2.png"][..]),
            ("roma", &["roma-0.png", "roma-1.png", "roma-2.png"][..]),
        ] {
            let name = format!("{}_PLATES", film.to_ascii_uppercase());
            write!(rs, "pub const {name}: Option<&[&[u8]]> = ").unwrap();
            if files.iter().all(|f| art_dir.join(f).is_file()) {
                writeln!(rs, "Some(&[").unwrap();
                for file in files {
                    writeln!(
                        rs,
                        "include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/art/{file}\")),"
                    )
                    .unwrap();
                }
                writeln!(rs, "]);").unwrap();
            } else {
                println!("cargo:warning=Incomplete {film} plates, using procedural scene");
                writeln!(rs, "None;").unwrap();
            }
        }
    }

    for (const_name, file, entry) in shaders {
        let mut hlsl_path = src_dir.join(file);
        if *entry == "stage_ps" {
            // Use the very same source as the runtime fallback, which has no
            // filesystem include handler when launched from a portable ZIP.
            let shared = fs::read_to_string(src_dir.join("reels/stage.hlsl")).unwrap();
            let film = fs::read_to_string(&hlsl_path).unwrap();
            hlsl_path = out_dir.join(format!("{const_name}.hlsl"));
            let prefix = if const_name.ends_with("_CINEMA_PS") {
                "#define FORMA_CINEMA 1\n"
            } else {
                ""
            };
            fs::write(&hlsl_path, format!("{prefix}{shared}\n{film}")).unwrap();
        }
        let cso_name = format!("{}.cso", const_name.to_ascii_lowercase());
        let cso_path = out_dir.join(&cso_name);
        let mut compiled = false;

        if let Some(ref fxc_path) = fxc {
            let status = Command::new(fxc_path)
                .args([
                    "/nologo",
                    "/T",
                    if const_name.ends_with("_VS") {
                        "vs_5_0"
                    } else if const_name.ends_with("_PS") {
                        "ps_5_0"
                    } else {
                        "cs_5_0"
                    },
                    "/O3",
                    "/E",
                    entry,
                    "/Fo",
                    cso_path.to_str().unwrap(),
                    hlsl_path.to_str().unwrap(),
                ])
                .output();
            match status {
                Ok(out) if out.status.success() && cso_path.is_file() => {
                    compiled = true;
                }
                Ok(out) => {
                    let stderr = String::from_utf8_lossy(&out.stderr);
                    panic!("fxc.exe failed for {file}:{entry}:\n{stderr}");
                }
                Err(err) => {
                    println!("cargo:warning=failed to run fxc.exe for {file}:{entry}: {err}");
                }
            }
        }

        if compiled {
            writeln!(
                rs,
                "pub const {const_name}: &[u8] = include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{cso_name}\"));"
            )
            .unwrap();
        } else {
            writeln!(rs, "pub const {const_name}: &[u8] = &[];").unwrap();
        }
    }

    fn find_fxc() -> Option<PathBuf> {
        for var in ["FORMA_FXC_PATH", "GPUI_FXC_PATH"] {
            if let Ok(p) = std::env::var(var) {
                let pb = PathBuf::from(p);
                if pb.is_file() {
                    return Some(pb);
                }
            }
        }
        if let Ok(out) = Command::new("where.exe").arg("fxc.exe").output()
            && out.status.success()
        {
            if let Some(first) = String::from_utf8_lossy(&out.stdout).lines().next() {
                let pb = PathBuf::from(first.trim());
                if pb.is_file() {
                    return Some(pb);
                }
            }
        }
        let arch = match std::env::consts::ARCH {
            "x86_64" => "x64",
            "aarch64" => "arm64",
            _ => "x64",
        };
        let kits_bin = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
        if let Ok(entries) = fs::read_dir(kits_bin) {
            let mut versions: Vec<(Vec<u32>, PathBuf)> = entries
                .flatten()
                .filter_map(|e| {
                    let name = e.file_name().into_string().ok()?;
                    let parts: Vec<u32> = name
                        .split('.')
                        .map(|p| p.parse::<u32>().ok())
                        .collect::<Option<Vec<_>>>()?;
                    let candidate = e.path().join(arch).join("fxc.exe");
                    candidate.is_file().then_some((parts, candidate))
                })
                .collect();
            versions.sort_by(|a, b| a.0.cmp(&b.0));
            if let Some((_, best)) = versions.pop() {
                return Some(best);
            }
        }
        None
    }
}
