fn main() {
    #[cfg(windows)]
    {
        build_station();
        println!("cargo:rerun-if-changed=resources/forma-hifi.rc");
        println!("cargo:rerun-if-changed=resources/forma-hifi.ico");
        println!("cargo:rerun-if-changed=resources/fonts");
        let ink = "../../vendor/folia-rust/assets/nebbia";
        for file in ["NOTICE.txt", "COPYING.txt", "ARPHICPL.TXT"] {
            println!("cargo:rerun-if-changed={ink}/{file}");
        }
        embed_resource::compile(
            "resources/forma-hifi.rc",
            embed_resource::ParamsIncludeDirs(["resources", ink]),
        )
        .manifest_required()
        .expect("compile Forma HiFi icon");
    }
}

#[cfg(windows)]
fn build_station() {
    use std::{
        env,
        path::{Path, PathBuf},
        process::Command,
    };
    let kit = Path::new("../../tools/forma-scenes");
    for file in [
        "scene.hlsl",
        "wall.hlsl",
        "projections.hlsli",
        "theme.h",
        "lettering.h",
        "growth.h",
        "traces.h",
        "themes/wall.json",
    ] {
        println!("cargo:rerun-if-changed={}", kit.join(file).display());
    }
    println!("cargo:rerun-if-changed=native/relief.cpp");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut builder = cc::Build::new();
    builder
        .cpp(true)
        .std("c++20")
        .include(kit)
        .include(&out)
        .flag("/utf-8")
        .flag("/EHsc")
        .file("native/relief.cpp");
    let compiler = builder.get_compiler();
    let fxc = ["FORMA_FXC_PATH", "GPUI_FXC_PATH"]
        .into_iter()
        .find_map(|key| {
            println!("cargo:rerun-if-env-changed={key}");
            env::var_os(key).map(PathBuf::from).filter(|p| p.is_file())
        })
        .or_else(|| {
            compiler.get_envs().find_map(|(key, paths)| {
                if !key.eq_ignore_ascii_case("PATH") {
                    return None;
                }
                env::split_paths(paths)
                    .map(|p| p.join("fxc.exe"))
                    .find(|p| p.is_file())
            })
        })
        .unwrap_or_else(|| "fxc.exe".into());
    for (entry, model) in [
        ("vertex", "vs_5_0"),
        ("stonePS", "ps_5_0"),
        ("reliefPS", "ps_5_0"),
        ("light", "ps_5_0"),
        ("mirrorCached", "ps_5_0"),
        ("spacePS", "ps_5_0"),
        ("stageComposite", "ps_5_0"),
    ] {
        let result = Command::new(&fxc)
            .args([
                "/nologo",
                "/O3",
                "/D",
                "FORMA_PLAYER=1",
                "/T",
                model,
                "/E",
                entry,
                "/Vn",
            ])
            .arg(format!("{entry}Code"))
            .arg("/Fh")
            .arg(out.join(format!("{entry}.h")))
            .arg(kit.join("wall.hlsl"))
            .status()
            .expect("Windows SDK fxc.exe for DOOM");
        assert!(result.success(), "DOOM shader {entry}");
    }
    builder.compile("forma_relief");
    for library in ["d2d1", "dwrite", "windowsapp", "d3d11"] {
        println!("cargo:rustc-link-lib={library}");
    }
}
