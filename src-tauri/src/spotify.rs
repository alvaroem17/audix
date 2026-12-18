//! Enlaces de Spotify: de ellos solo se sacan los datos de cada canción
//! (título, artistas y duración) para buscarla en YouTube. El audio nunca sale
//! de Spotify.
//!
//! Los datos se leen de la página pública que Spotify ofrece para incrustar su
//! reproductor en otras webs (`open.spotify.com/embed/…`), que los lleva en un
//! JSON. No hace falta cuenta ni claves, pero si Spotify cambia esa página,
//! esto deja de funcionar hasta que se adapte.

use serde_json::Value;

/// La página incrustada de una playlist trae como mucho estas canciones.
pub const TOPE_PLAYLIST: usize = 100;

/// Margen para dar por buena la duración de un vídeo frente a la de Spotify.
const MARGEN_MS: u64 = 10_000;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tipo {
    Cancion,
    Album,
    Playlist,
}

impl Tipo {
    fn ruta(self) -> &'static str {
        match self {
            Tipo::Cancion => "track",
            Tipo::Album => "album",
            Tipo::Playlist => "playlist",
        }
    }
}

/// Lo que se sabe de una canción para buscarla y etiquetarla.
#[derive(Clone, PartialEq, Debug)]
pub struct Cancion {
    pub id: String,
    pub titulo: String,
    /// Tal como los da Spotify, separados por comas. No se separan: hay
    /// artistas con coma en el nombre.
    pub artistas: String,
    pub duracion_ms: u64,
    pub album: Option<String>,
}

impl Cancion {
    pub fn enlace(&self) -> String {
        format!("https://open.spotify.com/track/{}", self.id)
    }

    /// Lo que se enseña en la cola.
    pub fn nombre(&self) -> String {
        format!("{} – {}", self.artistas, self.titulo)
    }
}

#[derive(Debug)]
pub struct Lista {
    /// Carpeta donde dejar las canciones de un álbum o playlist.
    pub carpeta: Option<String>,
    pub canciones: Vec<Cancion>,
    /// La playlist puede tener más canciones de las que trae la página.
    pub cortada: bool,
}

/// Si el texto es un enlace de Spotify, qué es y su id. `None` si no es de
/// Spotify; `Some(Err)` si lo es pero no se puede usar.
pub fn enlace(texto: &str) -> Option<Result<(Tipo, String), String>> {
    let texto = texto.trim();
    if let Some(resto) = texto.strip_prefix("spotify:") {
        let mut partes = resto.split(':');
        let (tipo, id) = (partes.next()?, partes.next().unwrap_or(""));
        return Some(tipo_e_id(tipo, id));
    }
    let url = tauri::Url::parse(texto).ok()?;
    let host = url.host_str()?.to_ascii_lowercase();
    if host == "spotify.link" || host.ends_with(".spotify.link") || host == "spotify.app.link" {
        return Some(Err(
            "Los enlaces cortos de Spotify no valen: ábrelo en el navegador y copia el de open.spotify.com".into(),
        ));
    }
    if host != "open.spotify.com" && host != "play.spotify.com" {
        return None;
    }
    // Rutas como /intl-es/track/ID o /embed/album/ID.
    let partes: Vec<&str> = url
        .path_segments()?
        .filter(|p| !p.is_empty() && *p != "embed" && !p.starts_with("intl-"))
        .collect();
    let tipo = partes.first().copied().unwrap_or("");
    let id = partes.get(1).copied().unwrap_or("");
    Some(tipo_e_id(tipo, id))
}

fn tipo_e_id(tipo: &str, id: &str) -> Result<(Tipo, String), String> {
    let tipo = match tipo {
        "track" => Tipo::Cancion,
        "album" => Tipo::Album,
        "playlist" => Tipo::Playlist,
        _ => return Err("De Spotify solo se admiten canciones, álbumes y playlists".into()),
    };
    if id.len() != 22 || !id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err("Ese enlace de Spotify no está completo".into());
    }
    Ok((tipo, id.to_string()))
}

/// Baja la página de Spotify y saca las canciones. Bloquea: hay que llamarla
/// fuera del hilo de la interfaz.
pub fn lista(tipo: Tipo, id: &str) -> Result<Lista, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(15)))
        .build()
        .into();
    let html = agent
        .get(&format!(
            "https://open.spotify.com/embed/{}/{id}",
            tipo.ruta()
        ))
        .header("User-Agent", "Audix")
        .call()
        .map_err(|e| format!("no se pudo abrir Spotify: {e}"))?
        .body_mut()
        .read_to_string()
        .map_err(|e| e.to_string())?;
    leer(&html, tipo)
}

const CAMBIADA: &str =
    "No se pudieron leer los datos de Spotify: puede que hayan cambiado su página";

/// Saca las canciones del JSON que lleva la página incrustada.
pub fn leer(html: &str, tipo: Tipo) -> Result<Lista, String> {
    const INICIO: &str = r#"<script id="__NEXT_DATA__" type="application/json">"#;
    let desde = html.find(INICIO).ok_or(CAMBIADA)? + INICIO.len();
    let hasta = html[desde..].find("</script>").ok_or(CAMBIADA)? + desde;
    let datos: Value = serde_json::from_str(&html[desde..hasta]).map_err(|_| CAMBIADA)?;
    let props = &datos["props"]["pageProps"];
    if props["status"].as_u64() == Some(404) {
        return Err("Spotify dice que ese enlace no existe o es privado".into());
    }
    let e = &props["state"]["data"]["entity"];
    if !e.is_object() {
        return Err(CAMBIADA.into());
    }
    let texto = |v: &Value| v.as_str().unwrap_or("").trim().to_string();

    if tipo == Tipo::Cancion {
        let artistas: Vec<String> = e["artists"]
            .as_array()
            .map(|a| a.iter().map(|x| texto(&x["name"])).collect())
            .unwrap_or_default();
        let c = Cancion {
            id: id_de(&e["uri"]).ok_or(CAMBIADA)?,
            titulo: texto(&e["name"]),
            artistas: artistas.join(", "),
            duracion_ms: e["duration"].as_u64().unwrap_or(0),
            album: None,
        };
        if c.titulo.is_empty() {
            return Err(CAMBIADA.into());
        }
        return Ok(Lista {
            carpeta: None,
            canciones: vec![c],
            cortada: false,
        });
    }

    let nombre = texto(&e["name"]);
    let album = (tipo == Tipo::Album && !nombre.is_empty()).then(|| nombre.clone());
    let pistas = e["trackList"].as_array().ok_or(CAMBIADA)?;
    let canciones: Vec<Cancion> = pistas
        .iter()
        // En una playlist puede haber episodios de podcast: esos no.
        .filter(|p| p["entityType"].as_str().unwrap_or("track") == "track")
        .filter_map(|p| {
            Some(Cancion {
                id: id_de(&p["uri"])?,
                titulo: Some(texto(&p["title"])).filter(|t| !t.is_empty())?,
                artistas: texto(&p["subtitle"]),
                duracion_ms: p["duration"].as_u64().unwrap_or(0),
                album: album.clone(),
            })
        })
        .collect();
    if canciones.is_empty() {
        return Err("Esa lista de Spotify no tiene canciones".into());
    }
    Ok(Lista {
        carpeta: carpeta(&nombre),
        cortada: tipo == Tipo::Playlist && pistas.len() >= TOPE_PLAYLIST,
        canciones,
    })
}

fn id_de(uri: &Value) -> Option<String> {
    let id = uri.as_str()?.rsplit(':').next()?;
    (!id.is_empty()).then(|| id.to_string())
}

/// Nombre de carpeta válido en cualquier sistema.
fn carpeta(nombre: &str) -> Option<String> {
    let limpio: String = nombre
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let limpio = limpio.trim().trim_end_matches('.').trim();
    (!limpio.is_empty()).then(|| limpio.to_string())
}

/// Qué buscar en YouTube.
pub fn busqueda(c: &Cancion) -> String {
    let consulta = if c.artistas.is_empty() {
        c.titulo.clone()
    } else {
        format!("{} - {}", c.artistas, c.titulo)
    };
    format!("ytsearch5:{consulta}")
}

/// Elige un vídeo de los resultados de la búsqueda (`yt-dlp --flat-playlist -J`).
/// Gana el primero, en el orden de YouTube, cuya duración se parece a la de
/// Spotify; si ninguno se parece, el de duración más cercana. Así se evitan
/// versiones en directo o alargadas.
pub fn elegir(json: &str, duracion_ms: u64) -> Result<String, String> {
    let datos: Value =
        serde_json::from_str(json).map_err(|_| "yt-dlp no devolvió resultados".to_string())?;
    let videos: Vec<(String, Option<u64>)> = datos["entries"]
        .as_array()
        .map(|v| v.as_slice())
        .unwrap_or_default()
        .iter()
        .filter_map(|e| {
            let url = match e["url"].as_str() {
                Some(u) => u.to_string(),
                None => format!("https://www.youtube.com/watch?v={}", e["id"].as_str()?),
            };
            let ms = e["duration"].as_f64().map(|s| (s * 1000.0) as u64);
            Some((url, ms))
        })
        .collect();
    if videos.is_empty() {
        return Err("YouTube no encontró nada para esa canción".into());
    }
    if duracion_ms == 0 {
        return Ok(videos[0].0.clone());
    }
    let dif = |ms: u64| ms.abs_diff(duracion_ms);
    if let Some((url, _)) = videos
        .iter()
        .find(|(_, ms)| ms.is_some_and(|ms| dif(ms) <= MARGEN_MS))
    {
        return Ok(url.clone());
    }
    let mas_cercano = videos
        .iter()
        .filter_map(|(url, ms)| Some((url, dif((*ms)?))))
        .min_by_key(|(_, d)| *d)
        .map(|(url, _)| url.clone());
    Ok(mas_cercano.unwrap_or_else(|| videos[0].0.clone()))
}

/// Argumentos de yt-dlp para que el archivo lleve el título, los artistas y
/// el álbum de Spotify (en el nombre y en las etiquetas), no los del vídeo.
pub fn argumentos(c: &Cancion) -> Vec<String> {
    let mut campos = vec![("title", c.titulo.as_str())];
    if !c.artistas.is_empty() {
        campos.push(("artist", &c.artistas));
    }
    if let Some(album) = &c.album {
        campos.push(("album", album));
    }
    let mut argv = Vec::new();
    for (campo, valor) in campos {
        argv.push("--parse-metadata".to_string());
        // «pre_process:» delante para que un título como «video» no se tome por
        // el momento en que aplicar la regla.
        argv.push(format!("pre_process:{}:(?P<{campo}>.+)", literal(valor)));
    }
    let plantilla = if c.artistas.is_empty() {
        "%(title)s.%(ext)s"
    } else {
        "%(artist)s - %(title)s.%(ext)s"
    };
    argv.extend(["-o".to_string(), plantilla.to_string()]);
    argv
}

/// Texto fijo dentro de `--parse-metadata`: «%» abre un campo de la plantilla
/// y «:» separa el origen del destino. Las barras invertidas se quitan para
/// que ninguna escape el separador.
fn literal(texto: &str) -> String {
    texto
        .replace('\\', "")
        .replace('%', "%%")
        .replace(':', "\\:")
        .replace(['\n', '\r'], " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pagina(json: &str) -> String {
        format!(
            r#"<html><head></head><body><script id="__NEXT_DATA__" type="application/json">{json}</script></body></html>"#
        )
    }

    #[test]
    fn reconoce_enlaces_de_spotify() {
        let id = "4LH4d3cOWNNsVw41Gqt2kv";
        for (texto, tipo) in [
            (format!("https://open.spotify.com/album/{id}"), Tipo::Album),
            (
                format!("https://open.spotify.com/intl-es/track/{id}?si=abc"),
                Tipo::Cancion,
            ),
            (
                format!("https://open.spotify.com/embed/playlist/{id}"),
                Tipo::Playlist,
            ),
            (format!("spotify:track:{id}"), Tipo::Cancion),
        ] {
            assert_eq!(enlace(&texto), Some(Ok((tipo, id.to_string()))), "{texto}");
        }
        assert_eq!(enlace("https://www.youtube.com/watch?v=abc"), None);
        assert_eq!(enlace("https://example.com/open.spotify.com/track/x"), None);
        for malo in [
            format!("https://open.spotify.com/artist/{id}"),
            format!("https://open.spotify.com/episode/{id}"),
            "https://open.spotify.com/track/corto".to_string(),
            "https://spotify.link/AbCdEf".to_string(),
        ] {
            assert!(matches!(enlace(&malo), Some(Err(_))), "{malo}");
        }
    }

    #[test]
    fn lee_una_cancion() {
        let html = pagina(
            r#"{"props":{"pageProps":{"state":{"data":{"entity":{"type":"track",
            "name":"Time","uri":"spotify:track:3TO7bbrUKrOSPGRTB5MeCz","duration":413000,
            "artists":[{"name":"Pink Floyd"}]}}}}}}"#,
        );
        let l = leer(&html, Tipo::Cancion).unwrap();
        assert_eq!(l.carpeta, None);
        assert_eq!(
            l.canciones,
            vec![Cancion {
                id: "3TO7bbrUKrOSPGRTB5MeCz".into(),
                titulo: "Time".into(),
                artistas: "Pink Floyd".into(),
                duracion_ms: 413000,
                album: None,
            }]
        );
        assert_eq!(
            l.canciones[0].enlace(),
            "https://open.spotify.com/track/3TO7bbrUKrOSPGRTB5MeCz"
        );
    }

    #[test]
    fn lee_un_album_y_salta_lo_que_no_es_cancion() {
        let html = pagina(
            r#"{"props":{"pageProps":{"state":{"data":{"entity":{"type":"album",
            "name":"The Dark Side of the Moon","trackList":[
              {"uri":"spotify:track:aaa","title":"Speak to Me","subtitle":"Pink Floyd","duration":67000},
              {"uri":"spotify:episode:bbb","title":"Un podcast","subtitle":"X","entityType":"episode"},
              {"uri":"spotify:track:ccc","title":"Time","subtitle":"Pink Floyd","duration":413000}
            ]}}}}}}"#,
        );
        let l = leer(&html, Tipo::Album).unwrap();
        assert_eq!(l.carpeta.as_deref(), Some("The Dark Side of the Moon"));
        assert!(!l.cortada);
        let titulos: Vec<_> = l.canciones.iter().map(|c| c.titulo.as_str()).collect();
        assert_eq!(titulos, ["Speak to Me", "Time"]);
        assert_eq!(
            l.canciones[1].album.as_deref(),
            Some("The Dark Side of the Moon")
        );
    }

    #[test]
    fn avisa_si_la_playlist_puede_estar_cortada() {
        let pistas: Vec<String> = (0..TOPE_PLAYLIST)
            .map(|i| format!(r#"{{"uri":"spotify:track:t{i}","title":"T{i}","subtitle":"A"}}"#))
            .collect();
        let html = pagina(&format!(
            r#"{{"props":{{"pageProps":{{"state":{{"data":{{"entity":{{"name":"Mix: 80/90s?","trackList":[{}]}}}}}}}}}}}}"#,
            pistas.join(",")
        ));
        let l = leer(&html, Tipo::Playlist).unwrap();
        assert!(l.cortada);
        assert_eq!(l.carpeta.as_deref(), Some("Mix_ 80_90s_"));
        assert_eq!(l.canciones[0].album, None);
    }

    #[test]
    fn errores_claros_si_no_existe_o_la_pagina_cambio() {
        let no_existe = pagina(r#"{"props":{"pageProps":{"status":404}}}"#);
        assert!(leer(&no_existe, Tipo::Playlist)
            .unwrap_err()
            .contains("no existe"));
        for rara in [
            "<html>sin datos</html>".to_string(),
            pagina("no es json"),
            pagina(r#"{"props":{"pageProps":{"state":{}}}}"#),
        ] {
            assert!(leer(&rara, Tipo::Album).unwrap_err().contains("cambiado"));
        }
    }

    #[test]
    fn elige_por_duracion() {
        // Resultados reales de «Pink Floyd - Time»; en Spotify dura 6:53.
        let json = r#"{"entries":[
            {"url":"https://www.youtube.com/watch?v=pulse","duration":400},
            {"url":"https://www.youtube.com/watch?v=oficial","duration":417},
            {"url":"https://www.youtube.com/watch?v=remaster","duration":426}]}"#;
        assert_eq!(
            elegir(json, 413_000).unwrap(),
            "https://www.youtube.com/watch?v=oficial"
        );
        // Ninguno se parece: el más cercano.
        assert_eq!(
            elegir(json, 300_000).unwrap(),
            "https://www.youtube.com/watch?v=pulse"
        );
        // Sin duración de Spotify: el primero.
        assert_eq!(
            elegir(json, 0).unwrap(),
            "https://www.youtube.com/watch?v=pulse"
        );
        // Sin url pero con id; sin duración.
        assert_eq!(
            elegir(r#"{"entries":[{"id":"abc"}]}"#, 1000).unwrap(),
            "https://www.youtube.com/watch?v=abc"
        );
        assert!(elegir(r#"{"entries":[]}"#, 1000).is_err());
        assert!(elegir("", 1000).is_err());
    }

    #[test]
    fn etiquetas_y_nombre_de_spotify() {
        let c = Cancion {
            id: "x".into(),
            titulo: "100% Pure: Love \\o/".into(),
            artistas: "AC/DC, Tyler, The Creator".into(),
            duracion_ms: 1,
            album: Some("Live".into()),
        };
        assert_eq!(
            busqueda(&c),
            "ytsearch5:AC/DC, Tyler, The Creator - 100% Pure: Love \\o/"
        );
        assert_eq!(
            argumentos(&c),
            [
                "--parse-metadata",
                "pre_process:100%% Pure\\: Love o/:(?P<title>.+)",
                "--parse-metadata",
                "pre_process:AC/DC, Tyler, The Creator:(?P<artist>.+)",
                "--parse-metadata",
                "pre_process:Live:(?P<album>.+)",
                "-o",
                "%(artist)s - %(title)s.%(ext)s",
            ]
        );
    }
}
