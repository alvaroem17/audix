# Audix

App de escritorio para **convertir vídeos a audio** y **descargar vídeos o playlists de
YouTube**. Para Windows y macOS, sin instalación: descomprimes y haces doble clic.

- **Convertir** — arrastra archivos o carpetas enteras (busca vídeos también en las
  subcarpetas) y saca el audio en mp3, m4a, opus, ogg, flac o wav. El resultado va junto
  al vídeo original o a la carpeta que elijas.
- **Descargar** — pega o arrastra desde el navegador un enlace de un vídeo, una playlist o
  un canal. Arrastrando solo se aceptan webs conocidas de vídeo y música (YouTube, Twitch,
  Vimeo, SoundCloud, Bandcamp…); pegando, cualquiera de las que soporta yt-dlp. Solo el audio, o el vídeo con la resolución que quieras. El audio lleva la
  miniatura del vídeo como carátula (salvo en wav). Las playlists se guardan en su propia carpeta.
  Además de YouTube funcionan los cientos de webs que soporta yt-dlp.
- **Cola de descargas** — pega varios enlaces de golpe o ve añadiendo mientras bajan.
  Eliges cuántas van a la vez (de 1 a 4) y el resto espera su turno. Cada una se puede
  cancelar o reintentar por separado, y convertir sigue funcionando mientras tanto.
- **Enlaces de Spotify** — pega el enlace de una canción, un álbum o una playlist y Audix
  busca cada canción en YouTube. El archivo lleva el título, los artistas y el álbum
  tal como aparecen en Spotify. De Spotify no se descarga ningún audio (ver
  [Aviso legal](#aviso-legal)).

## Descargas

En la pestaña [Releases](../../releases) hay un archivo por sistema:

| Archivo | Qué es |
|---|---|
| `…-windows-x64-instalador.exe` | Instalador para Windows 10 y 11. |
| `…-macos-universal.dmg` | DMG para macOS, Intel y Apple Silicon. |

La primera vez que la abras te pedirá descargar las herramientas en las que se apoya
(unos 160 MB, una sola vez). No van dentro del instalador a propósito: ver más abajo.

La app no está firmada, así que la primera vez el sistema avisa:

- **Windows**: SmartScreen muestra "Windows protegió su PC" → *Más información* →
  *Ejecutar de todas formas*.
- **macOS**: clic derecho sobre `Audix.app` → *Abrir* → *Abrir*. Después se abre con doble
  clic como cualquier otra.

Firmar la app quitaría estos avisos, pero cuesta 99 €/año de cuenta de Apple Developer y
un certificado de firma para Windows.

## Cómo funciona por dentro

El trabajo pesado lo hacen programas probados, que Audix llama por debajo:

- [**ffmpeg**](https://ffmpeg.org) extrae y recodifica el audio.
- [**yt-dlp**](https://github.com/yt-dlp/yt-dlp) descarga de YouTube y compañía.
- [**deno**](https://deno.com), un runtime de JavaScript que yt-dlp usa para resolver los
  retos con los que YouTube protege sus vídeos ([EJS](https://github.com/yt-dlp/yt-dlp/wiki/EJS)).
  Es opcional: sin él yt-dlp descarga igual, pero avisa de que faltan formatos y los `403`
  son más probables. Por eso Audix lo baja junto a los otros dos y se lo pasa a yt-dlp con
  `--js-runtimes`, pero si falla no bloquea nada: la cabecera ofrece **Instalar deno** y
  **Actualizar a …** también lo trae si falta. Un deno del sistema anterior a la 2.3 no cuenta,
  porque yt-dlp lo rechaza.

Audix no los empaqueta: los descarga de sus repositorios oficiales la primera vez que la
abres, y los guarda en su carpeta de datos. Si ya los tienes instalados en el sistema,
usa esos y no descarga nada. Los scripts de EJS no hacen falta aparte: vienen dentro de los
ejecutables oficiales de yt-dlp.

**Por qué no van dentro del instalador.** Empaquetarlos daría una app más cómoda el primer
día y rota a los pocos meses: la copia de yt-dlp quedaría congelada en la fecha de
compilación y acabaría dando `403`. Al descargarlos, la copia siempre es la del día que
instalas, y la que se actualiza es la que de verdad usa la app, sin que convivan dos
versiones distintas ni se prometa un "portable" que en realidad escribe fuera de su
carpeta.

Mantener yt-dlp al día importa de verdad: YouTube cambia su extracción cada pocas semanas
y las versiones antiguas empiezan a devolver `HTTP Error 403: Forbidden`. Audix lo trata
como parte del producto, no como un detalle:

- La cabecera enseña siempre la versión instalada. Al abrir la app pregunta a GitHub
  cuál es la última: si hay una más nueva aparece **Actualizar a …**, que la baja (y tiene
  prioridad sobre la que haya en el sistema); si no, pone «al día». Sin conexión ofrece
  **Buscar actualizaciones** para volver a intentarlo.
- Si la versión pasa de unos dos meses y medio y no se ha podido confirmar que sea la
  última, avisa antes de que falle nada.
- Si una descarga falla con un `403` u otro error conocido, lo traduce a qué hacer en vez
  de dejar el mensaje en crudo.

### Enlaces de Spotify

Audix lee los datos de las canciones de la página pública que Spotify ofrece para
incrustar su reproductor, sin cuenta ni claves. Busca cada una en YouTube con yt-dlp y,
de los primeros resultados, se queda con el primero cuya duración se parezca a la de
Spotify, para no bajar versiones en directo o alargadas. El título, los artistas y el
álbum de Spotify van al nombre del archivo y a sus etiquetas.

## Desarrollo

Hecho con [Tauri 2](https://tauri.app): backend en Rust, interfaz en HTML, CSS y
JavaScript sin framework ni paso de compilación. En Windows y macOS usa el motor web que
el sistema ya trae (WebView2 y WKWebView), por eso el ejecutable ronda los 7 MB y no hay
nada que instalar.

```
src/                interfaz (index.html, styles.css, app.js)
src-tauri/src/      main.rs (comandos y ejecución) y tools.rs (ffmpeg, yt-dlp y deno)
scripts/            comprobación de las descargas y versionado
.github/workflows/  tests y compilación de las releases
```

Necesitas [Rust](https://rustup.rs) y el CLI de Tauri (`npm i -g @tauri-apps/cli@^2` o
`cargo install tauri-cli --version "^2"`). En Linux, además, `webkit2gtk` y `gtk3` para
poder probar en local.

```bash
cd src-tauri && cargo test          # incluye una conversión real con ffmpeg
cargo tauri dev                     # ventana en modo desarrollo
cargo tauri build                   # compilar para el sistema actual
```

Para ver la interfaz en un navegador sin compilar nada, sirve `src/` por HTTP con un
`window.__TAURI__` simulado.

### Publicar una versión

```bash
git tag v0.1.0 && git push origin v0.1.0
```

GitHub Actions compila en runners de Windows y macOS y crea la release. Antes de compilar
comprueba que las descargas de ffmpeg, yt-dlp y deno siguen vivas y que esa build de ffmpeg trae
los seis códecs, para no publicar una versión que no funcione en una máquina limpia. La
versión de la etiqueta se escribe sola en `tauri.conf.json` y `Cargo.toml`.

## Lo que no hace

- **No descarga audio de Spotify.** Sus canciones van protegidas con DRM y Audix no lo
  toca: de un enlace de Spotify solo lee el título, los artistas y la duración de cada
  canción, y el audio sale de YouTube. Por eso la calidad es la de YouTube.
- **Playlists de Spotify de más de 100 canciones**: solo entran las 100 primeras, que es
  lo que trae la página pública de la que se leen. Audix avisa cuando pasa.
- **Linux** no está entre los objetivos. El código compila y funciona, pero no se publican
  binarios porque Tauri necesita `webkit2gtk` instalado en el sistema.
- Un solo trabajo a la vez: la cola de conversión va archivo por archivo.

## Aviso legal

Audix es un proyecto personal e independiente. **No tiene relación con Spotify, YouTube,
Google ni ninguna otra web de la que se pueda descargar, ni está respaldado o aprobado por
ellas.** Sus nombres y marcas pertenecen a sus dueños y aquí solo se usan para decir con
qué enlaces funciona la app.

- Audix no aloja ni distribuye contenido: descarga, con [yt-dlp](https://github.com/yt-dlp/yt-dlp),
  lo que cada usuario le pide.
- De Spotify no descarga audio ni salta ninguna protección. Solo lee datos públicos de la
  canción (título, artistas, duración) para buscarla en YouTube. Si Spotify cambia esa
  página, esta función puede dejar de funcionar.
- Está pensada para uso personal. Cada usuario es responsable de lo que descarga y de
  respetar los derechos de autor y las condiciones de uso de cada servicio.

## Licencia

MIT.
