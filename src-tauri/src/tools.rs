//! Localización y descarga de las herramientas externas: ffmpeg, yt-dlp y deno.
//!
//! No viajan dentro de la app: se descargan de sus repos oficiales a la carpeta de
//! datos del usuario la primera vez que se abre. Si el sistema ya las tiene, se usan
//! esas. Empaquetarlas congelaría la copia de yt-dlp en la fecha de compilación, y
//! YouTube deja de servir a las versiones viejas a los pocos meses.
//!
//! deno es el runtime de JavaScript con el que yt-dlp resuelve los retos de
//! YouTube (<https://github.com/yt-dlp/yt-dlp/wiki/EJS>). Sin él la descarga
//! sigue funcionando, pero faltan formatos y los 403 son más probables, así que es
//! una mejora que se instala sola pero cuya falta no bloquea la app.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

use tauri::{AppHandle, Manager};

use crate::{log, progress};

/// Versión fijada de los binarios estáticos de ffmpeg. Se sube a mano tras comprobar
/// que la nueva sigue trayendo libmp3lame, aac, libopus, libvorbis, flac y pcm_s16le.
const FFMPEG_TAG: &str = "b6.1.1";

/// Versión mínima de deno que acepta yt-dlp (según la wiki de EJS). Una más
/// vieja en el PATH se ignora y se descarga la oficial.
const DENO_MIN: (u32, u32) = (2, 3);

pub const EXE: &str = if cfg!(windows) { ".exe" } else { "" };

/// Carpeta donde se guardan las herramientas descargadas por la app.
pub fn bin_dir(app: &AppHandle) -> PathBuf {
    app.path()
        .app_data_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("bin")
}

/// Busca una herramienta: primero la que ha descargado la app, que es la que
/// mantiene al día, y si no hay, la del PATH del sistema.
///
/// Quien no pueda descargar (un cortafuegos de empresa) puede dejar el binario a
/// mano en la carpeta que la ventana enseña al arrancar, que es `bin_dir`.
pub fn find(app: &AppHandle, name: &str) -> Option<PathBuf> {
    find_in(&[bin_dir(app)], name)
}

fn find_in(dirs: &[PathBuf], name: &str) -> Option<PathBuf> {
    let file = format!("{name}{EXE}");
    dirs.iter()
        .map(|d| d.join(&file))
        .find(|p| p.is_file())
        .or_else(|| which(&file))
}

/// deno utilizable por yt-dlp: el de la app o el del sistema, siempre que no sea
/// más viejo de lo que yt-dlp acepta (si no, yt-dlp lo descarta y vuelve el aviso).
pub fn find_deno(app: &AppHandle) -> Option<PathBuf> {
    find_deno_in(&[bin_dir(app)])
}

fn find_deno_in(dirs: &[PathBuf]) -> Option<PathBuf> {
    let file = format!("deno{EXE}");
    dirs.iter()
        .map(|d| d.join(&file))
        .chain(which(&file))
        .filter(|p| p.is_file())
        .find(|p| version(p).is_some_and(|v| deno_sirve(&v)))
}

/// ¿Cumple esta versión de deno («2.9.9») el mínimo de yt-dlp?
fn deno_sirve(v: &str) -> bool {
    let mut n = v
        .trim_start_matches('v')
        .split('.')
        .map(|x| x.parse::<u32>());
    match (n.next(), n.next()) {
        (Some(Ok(major)), Some(Ok(minor))) => (major, minor) >= DENO_MIN,
        _ => false,
    }
}

fn which(file: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|d| d.join(file))
        .find(|p| p.is_file())
}

/// Binarios oficiales a descargar según el sistema: (nombre final, URL). deno
/// viene comprimido en un zip con el ejecutable dentro.
fn sources() -> Vec<(&'static str, String)> {
    let ff = |arch: &str| {
        format!("https://github.com/eugeneware/ffmpeg-static/releases/download/{FFMPEG_TAG}/ffmpeg-{arch}")
    };
    let yt =
        |name: &str| format!("https://github.com/yt-dlp/yt-dlp/releases/latest/download/{name}");
    let deno = |target: &str| {
        format!("https://github.com/denoland/deno/releases/latest/download/deno-{target}.zip")
    };
    let cpu = if cfg!(target_arch = "aarch64") {
        "aarch64"
    } else {
        "x86_64"
    };
    if cfg!(windows) {
        vec![
            ("ffmpeg.exe", ff("win32-x64")),
            ("yt-dlp.exe", yt("yt-dlp.exe")),
            ("deno.exe", deno("x86_64-pc-windows-msvc")),
        ]
    } else if cfg!(target_os = "macos") {
        let arch = if cfg!(target_arch = "aarch64") {
            "darwin-arm64"
        } else {
            "darwin-x64"
        };
        vec![
            ("ffmpeg", ff(arch)),
            ("yt-dlp", yt("yt-dlp_macos")),
            ("deno", deno(&format!("{cpu}-apple-darwin"))),
        ]
    } else {
        let arch = if cfg!(target_arch = "aarch64") {
            "linux-arm64"
        } else {
            "linux-x64"
        };
        vec![
            ("ffmpeg", ff(arch)),
            ("yt-dlp", yt("yt-dlp_linux")),
            ("deno", deno(&format!("{cpu}-unknown-linux-gnu"))),
        ]
    }
}

/// Versión instalada de una herramienta, para poder enseñarla en la ventana.
pub fn version(bin: &Path) -> Option<String> {
    let stem = bin.file_stem()?.to_string_lossy().to_lowercase();
    // ffmpeg rechaza «--version» (sale con error y sin stdout); quiere un guion.
    let flag = if stem.starts_with("ffmpeg") || stem.starts_with("ffprobe") {
        "-version"
    } else {
        "--version"
    };
    let mut cmd = Command::new(bin);
    cmd.arg(flag);
    crate::hide_console(&mut cmd);
    let out = cmd.output().ok()?;
    let first = String::from_utf8_lossy(&out.stdout)
        .lines()
        .next()?
        .trim()
        .to_string();
    // yt-dlp imprime sólo el número; ffmpeg, «ffmpeg version 6.1.1 Copyright…»;
    // deno, «deno 2.9.9 (stable, release, x86_64-unknown-linux-gnu)».
    let rest = ["ffmpeg version ", "deno "]
        .iter()
        .find_map(|p| first.strip_prefix(p))
        .unwrap_or(&first);
    Some(rest.split_whitespace().next().unwrap_or(rest).to_string())
}

/// Baja la última versión de yt-dlp aunque ya hubiera una, y a la carpeta propia
/// de la app, que tiene prioridad sobre el PATH.
///
/// No es un capricho: YouTube cambia su extracción cada pocas semanas y las
/// versiones viejas empiezan a dar «HTTP Error 403: Forbidden». Si el sistema
/// trae un yt-dlp antiguo, la app tiene que poder pasar por encima.
pub fn update_ytdlp(app: &AppHandle) -> Result<(), String> {
    let dir = bin_dir(app);
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("no se pudo crear {}: {e}", dir.display()))?;
    let (file, url) = sources()
        .into_iter()
        .find(|(name, _)| name.starts_with("yt-dlp"))
        .ok_or("no hay descarga de yt-dlp para este sistema")?;
    log(
        app,
        format!("Descargando la última versión de yt-dlp de {url}"),
    );
    fetch(app, &url, &dir.join(file), "yt-dlp")?;
    let nueva = version(&dir.join(file)).unwrap_or_else(|| "?".into());
    log(
        app,
        format!("✔ yt-dlp {nueva} instalado en {}", dir.display()),
    );
    // Quien instaló antes de que Audix bajara deno lo recibe al actualizar, que
    // es justo lo que pulsa cuando YouTube empieza a fallar.
    if find_deno(app).is_none() {
        install_deno(app, &dir);
    }
    Ok(())
}

/// Última versión publicada de yt-dlp según GitHub. Se pregunta una vez al
/// abrir la app y cuando el usuario lo pide: la API deja 60 consultas por hora.
pub fn latest_ytdlp() -> Result<String, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(10)))
        .build()
        .into();
    let body = agent
        .get("https://api.github.com/repos/yt-dlp/yt-dlp/releases/latest")
        .header("User-Agent", "Audix")
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("no se pudo consultar GitHub: {e}"))?
        .body_mut()
        .read_to_string()
        .map_err(|e| e.to_string())?;
    tag_de(&body)
}

fn tag_de(json: &str) -> Result<String, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    v["tag_name"]
        .as_str()
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .ok_or_else(|| "GitHub no dijo qué versión es la última".into())
}

/// Si `ultima` es más nueva que `instalada`. Las versiones de yt-dlp son fechas
/// («2026.12.01»); las nightly añaden un número más («2026.12.01.123456») y
/// cuentan como posteriores a la estable de ese día.
pub fn hay_nueva(instalada: &str, ultima: &str) -> bool {
    let partes = |v: &str| -> Vec<u64> {
        v.split('.')
            .map(|x| x.trim().parse().unwrap_or(0))
            .collect()
    };
    partes(ultima) > partes(instalada)
}

/// Descarga deno. Un fallo aquí no es fatal: yt-dlp funciona sin él, sólo que
/// peor, así que se avisa en el detalle y se sigue.
fn install_deno(app: &AppHandle, dir: &Path) {
    let Some((file, url)) = sources().into_iter().find(|(n, _)| n.starts_with("deno")) else {
        return;
    };
    log(app, format!("Descargando deno de {url}"));
    let zip = dir.join("deno.zip");
    let hecho =
        fetch(app, &url, &zip, "deno").and_then(|()| unzip_one(&zip, file, &dir.join(file)));
    let _ = std::fs::remove_file(&zip);
    match hecho {
        Ok(()) => log(app, "✔ deno listo"),
        Err(e) => log(
            app,
            format!(
                "⚠ {e}. Las descargas siguen funcionando, pero a YouTube le faltarán formatos."
            ),
        ),
    }
}

/// Descarga las herramientas que falten. Se llama desde un hilo aparte.
pub fn install(app: &AppHandle) -> Result<(), String> {
    let dir = bin_dir(app);
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("no se pudo crear {}: {e}", dir.display()))?;
    for (file, url) in sources() {
        let name = file.trim_end_matches(".exe");
        if name == "deno" {
            if find_deno(app).is_some() {
                log(app, "deno ya disponible, no se descarga");
            } else {
                install_deno(app, &dir);
            }
            continue;
        }
        if find(app, name).is_some() {
            log(app, format!("{name} ya disponible, no se descarga"));
            continue;
        }
        log(app, format!("Descargando {name} de {url}"));
        fetch(app, &url, &dir.join(file), name)?;
        log(app, format!("✔ {name} listo"));
    }
    log(app, format!("Herramientas en {}", dir.display()));
    Ok(())
}

/// Descarga a un fichero `.part` y renombra al terminar, para no dejar
/// binarios a medias si se corta la conexión.
fn fetch(app: &AppHandle, url: &str, dst: &Path, name: &str) -> Result<(), String> {
    let resp = ureq::get(url)
        .call()
        .map_err(|e| format!("no se pudo descargar {name}: {e}"))?;
    let total: u64 = resp
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);

    let tmp = dst.with_extension("part");
    let mut out = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
    let mut reader = resp.into_body().into_reader();
    let mut buf = vec![0u8; 1 << 16];
    let mut done: u64 = 0;
    let mut next_report: u64 = 0;
    loop {
        let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        done += n as u64;
        if done >= next_report {
            next_report = done + (1 << 21); // informa cada 2 MB
            let frac = if total > 0 {
                done as f64 / total as f64
            } else {
                0.0
            };
            let mb = |b: u64| b as f64 / 1_048_576.0;
            let txt = if total > 0 {
                format!("{name}: {:.0} de {:.0} MB", mb(done), mb(total))
            } else {
                format!("{name}: {:.0} MB", mb(done))
            };
            progress(app, frac, txt);
        }
    }
    drop(out);
    std::fs::rename(&tmp, dst).map_err(|e| e.to_string())?;
    set_executable(dst);
    Ok(())
}

/// Saca un único fichero de un zip (el ejecutable de deno) sin dejarlo a medias.
fn unzip_one(zip: &Path, file: &str, dst: &Path) -> Result<(), String> {
    let err = |e: &dyn std::fmt::Display| format!("no se pudo descomprimir {file}: {e}");
    let f = std::fs::File::open(zip).map_err(|e| err(&e))?;
    let mut archive = zip::ZipArchive::new(f).map_err(|e| err(&e))?;
    let mut entry = archive.by_name(file).map_err(|e| err(&e))?;
    let tmp = dst.with_extension("part");
    let mut out = std::fs::File::create(&tmp).map_err(|e| err(&e))?;
    std::io::copy(&mut entry, &mut out).map_err(|e| err(&e))?;
    drop(out);
    std::fs::rename(&tmp, dst).map_err(|e| err(&e))?;
    set_executable(dst);
    Ok(())
}

#[cfg(unix)]
fn set_executable(p: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755));
}

#[cfg(not(unix))]
fn set_executable(_p: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    /// La carpeta propia de la app tiene que ganarle al PATH: es donde cae la
    /// versión nueva al pulsar «Actualizar», y si no gana el botón no sirve de nada.
    #[test]
    fn la_carpeta_de_la_app_manda_sobre_el_path() {
        let base = std::env::temp_dir().join("audix-test-find");
        let _ = std::fs::remove_dir_all(&base);
        let bin = base.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let file = format!("ffmpeg{EXE}");
        std::fs::write(bin.join(&file), b"falso").unwrap();

        // La copia de la app gana, haya o no un ffmpeg del sistema en el PATH.
        // (Ojo: nada de dar por hecho que hay ffmpeg instalado; en los runners
        // de Windows y macOS no lo hay y el test reventaba ahí.)
        assert_eq!(
            find_in(std::slice::from_ref(&bin), "ffmpeg"),
            Some(bin.join(&file))
        );
        // Sin copia propia se cae al PATH, que en una máquina limpia es None.
        assert_eq!(
            find_in(&[base.join("no-existe")], "ffmpeg"),
            which(&file),
            "sin copia propia debe usar la del sistema, si lo hay"
        );
        assert!(find_in(std::slice::from_ref(&bin), "programa-que-no-existe-xyz").is_none());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// La versión se enseña en la ventana y es el dato con el que se diagnostica
    /// un 403 de YouTube, así que tiene que salir limpia, sin el «ffmpeg version».
    #[test]
    fn lee_la_version_de_las_herramientas() {
        for name in ["ffmpeg", "yt-dlp", "deno"] {
            let Some(bin) = which(&format!("{name}{EXE}")) else {
                eprintln!("sin {name} en el PATH, se omite");
                continue;
            };
            let v = version(&bin).unwrap_or_default();
            assert!(!v.is_empty(), "{name} no devolvió versión");
            assert!(!v.contains(' '), "{name}: versión con ruido: {v:?}");
            // Valen «2026.10.26», «n9.0.1» o «7.0.2-static»: lo que no vale es
            // que se cuele la frase entera de ffmpeg.
            assert!(
                v.len() < 32 && v.chars().any(|c| c.is_ascii_digit()),
                "{name}: versión con pinta rara: {v:?}"
            );
        }
    }

    #[test]
    fn hay_descargas_para_este_sistema() {
        let s = sources();
        assert_eq!(s.len(), 3, "hacen falta ffmpeg, yt-dlp y deno");
        assert!(s
            .iter()
            .all(|(_, url)| url.starts_with("https://github.com/")));
        assert!(s.iter().any(|(name, _)| name.starts_with("ffmpeg")));
        assert!(s.iter().any(|(name, _)| name.starts_with("yt-dlp")));
        let (file, url) = s.iter().find(|(n, _)| n.starts_with("deno")).unwrap();
        assert_eq!(*file, format!("deno{EXE}"));
        assert!(url.starts_with("https://github.com/denoland/deno/releases/latest/download/deno-"));
        assert!(url.ends_with(".zip"), "deno se publica en zip: {url}");
    }

    /// yt-dlp descarta los deno anteriores a 2.3 y vuelve a dar el aviso, así
    /// que uno viejo en el PATH no cuenta y se baja el oficial.
    #[test]
    fn compara_versiones_de_ytdlp() {
        assert!(hay_nueva("2026.11.01", "2026.12.10"));
        assert!(hay_nueva("2025.12.31", "2026.01.01"));
        assert!(!hay_nueva("2026.12.10", "2026.12.10"));
        assert!(
            !hay_nueva("2026.12.10.123456", "2026.12.10"),
            "nightly del mismo día"
        );
        assert!(!hay_nueva("2027.01.02", "2026.12.10"));
        assert!(
            hay_nueva("", "2026.12.10"),
            "sin versión conocida, se ofrece"
        );
    }

    #[test]
    fn lee_la_ultima_version_de_la_respuesta_de_github() {
        assert_eq!(
            tag_de(r#"{"tag_name":"2026.12.10","name":"yt-dlp 2026.12.10"}"#).unwrap(),
            "2026.12.10"
        );
        assert!(tag_de(r#"{"message":"API rate limit exceeded"}"#).is_err());
        assert!(tag_de("<html>").is_err());
    }

    #[test]
    fn version_minima_de_deno() {
        for ok in ["2.3.0", "2.9.9", "v2.10.1", "3.0.0"] {
            assert!(deno_sirve(ok), "{ok} debería valer");
        }
        for mal in ["2.2.9", "1.46.3", "", "deno", "2"] {
            assert!(!deno_sirve(mal), "{mal:?} no debería valer");
        }
    }

    /// El zip oficial de deno trae el ejecutable suelto en la raíz; hay que
    /// sacarlo entero, con permiso de ejecución y sin dejar el `.part`.
    #[test]
    fn saca_el_ejecutable_del_zip() {
        let dir = std::env::temp_dir().join("audix-test-unzip");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let zip_path = dir.join("deno.zip");
        let file = format!("deno{EXE}");
        let contenido = b"binario de mentira".repeat(1000);
        {
            let mut w = zip::ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            w.start_file(file.as_str(), opts).unwrap();
            w.write_all(&contenido).unwrap();
            w.finish().unwrap();
        }
        let dst = dir.join(&file);
        unzip_one(&zip_path, &file, &dst).unwrap();
        assert_eq!(std::fs::read(&dst).unwrap(), contenido);
        assert!(!dst.with_extension("part").exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let modo = std::fs::metadata(&dst).unwrap().permissions().mode();
            assert!(modo & 0o111 != 0, "deno tiene que quedar ejecutable");
        }
        assert!(unzip_one(&zip_path, "otro", &dir.join("otro")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
