const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const { open } = window.__TAURI__.dialog;
const { getCurrentWebview } = window.__TAURI__.webview;
const { revealItemInDir } = window.__TAURI__.opener;

const FORMATS = ["mp3", "m4a", "opus", "ogg", "flac", "wav"];
const BITRATES = ["128k", "192k", "256k", "320k"];
const HEIGHTS = ["mejor", "2160", "1440", "1080", "720", "480"];
const PARALLEL = ["1", "2", "3", "4"];
// Los formatos sin pérdida ignoran el bitrate.
const LOSSLESS = ["flac", "wav"];

const $ = (id) => document.getElementById(id);

const showLog = (visible) => {
  $("log").classList.toggle("hidden", !visible);
  $("toggleLog").textContent = visible ? "Ocultar detalle" : "Ver detalle";
};

// Las rutas largas no caben. Se enseñan las dos últimas carpetas y la completa
// queda en el tooltip. Vale para separadores de Windows y de macOS.
const shortPath = (p) => {
  const parts = p.split(/[\\/]/).filter(Boolean);
  return parts.length > 2 ? "…/" + parts.slice(-2).join("/") : p;
};
const fill = (el, items, i = 0) => {
  el.innerHTML = items.map((x) => `<option>${x}</option>`).join("");
  el.selectedIndex = i;
};

let files = [];
let convertOut = "";
let downloadOut = "";
let busy = false;
let lastOut = "";
let tab = "convert";
// Lo último que dijo la conversión (o la preparación de herramientas), para
// poder volver a enseñarlo al cambiar de pestaña.
let conv = { value: 0, status: "Listo" };
let cola = { max: 2, filas: [] };

// ---------------------------------------------------------------- arranque

fill($("cFormat"), FORMATS);
fill($("cBitrate"), BITRATES, 1);
fill($("dFormat"), FORMATS);
fill($("dBitrate"), BITRATES, 1);
fill($("dHeight"), HEIGHTS, 3);
// La preferencia de simultáneas se recuerda entre sesiones.
fill($("dParallel"), PARALLEL, PARALLEL.indexOf(localStorage.getItem("simultaneas") || "2"));
invoke("set_simultaneas", { n: +$("dParallel").value });
invoke("cola").then(pintarCola);

invoke("default_out").then((p) => {
  downloadOut = p;
  render();
});
refreshTools();

// ---------------------------------------------------------------- pestañas

document.querySelectorAll(".tabs button").forEach((b) => {
  b.onclick = () => {
    tab = b.dataset.tab;
    document.querySelectorAll(".tabs button").forEach((x) => x.classList.toggle("active", x === b));
    $("tab-convert").classList.toggle("hidden", tab !== "convert");
    $("tab-download").classList.toggle("hidden", tab !== "download");
    render();
  };
});

// ------------------------------------------------------------ herramientas

async function refreshTools() {
  showTools(await invoke("tool_status"));
}

function showTools(t) {
  ultimasHerramientas = t;
  const missing = [!t.ffmpeg.found && "ffmpeg", !t.ytdlp.found && "yt-dlp"].filter(Boolean);

  // Sin herramientas no funciona nada, así que la pantalla de preparación
  // sustituye a la app entera en vez de ser un avisito en la cabecera.
  setupMode(missing, t.dir);
  const box = $("tools");
  box.classList.toggle("hidden", missing.length > 0);
  if (missing.length) return;

  // La versión de yt-dlp siempre a la vista: es el dato que explica casi todos
  // los fallos de descarga. Al lado, si está al día o si hay una más nueva.
  box.textContent = `yt-dlp ${t.ytdlp.version || "?"} `;
  box.title =
    `${t.ytdlp.path}\nffmpeg ${t.ffmpeg.version} — ${t.ffmpeg.path}` +
    (t.deno.found ? `\ndeno ${t.deno.version} — ${t.deno.path}` : "\nsin deno");
  pintarNovedad(box);
  // deno no bloquea (yt-dlp descarga sin él), pero sin él YouTube da menos
  // formatos y más 403: se ofrece al lado, sin sacar la pantalla de preparación.
  if (!t.deno.found) addAction(box, "Instalar deno", "install_tools");
  avisarSiEsViejo(t.ytdlp.version);
  // Se pregunta a GitHub al arrancar y tras actualizar, no cada vez que se
  // refresca la cabecera (pasa al acabar cada trabajo).
  if (novedad.estado === "pendiente") comprobarNovedad();
}

// ------------------------------------------------------------ actualizaciones

// pendiente → buscando → nueva | al-dia | error
let novedad = { estado: "pendiente" };

async function comprobarNovedad() {
  novedad = { estado: "buscando" };
  pintarCabecera();
  try {
    const r = await invoke("check_ytdlp");
    novedad = { estado: r.hay_nueva ? "nueva" : "al-dia", ...r, hora: new Date() };
  } catch (e) {
    novedad = { estado: "error", error: String(e) };
  }
  pintarCabecera();
}

let ultimasHerramientas = null;
const pintarCabecera = () => ultimasHerramientas && showTools(ultimasHerramientas);

function pintarNovedad(box) {
  const b = document.createElement("button");
  b.className = "link";
  switch (novedad.estado) {
    case "nueva":
      b.textContent = `Actualizar a ${novedad.ultima}`;
      b.classList.add("update");
      b.onclick = () => {
        // Al terminar llega el evento «tools» y se vuelve a comprobar.
        novedad = { estado: "pendiente" };
        run("update_ytdlp");
      };
      break;
    case "al-dia":
      b.textContent = "al día";
      b.classList.add("quiet");
      b.title = `Es la última versión (comprobado a las ${novedad.hora.toLocaleTimeString().slice(0, 5)}). Pulsa para volver a mirar.`;
      b.onclick = comprobarNovedad;
      break;
    case "error":
      b.textContent = "Buscar actualizaciones";
      b.title = `No se pudo comprobar: ${novedad.error}`;
      b.onclick = comprobarNovedad;
      break;
    default:
      b.textContent = "buscando actualizaciones…";
      b.classList.add("quiet");
      b.disabled = true;
  }
  box.appendChild(b);
}

function setupMode(missing, dir) {
  const activo = missing.length > 0;
  $("setup").classList.toggle("hidden", !activo);
  document.querySelector(".tabs").classList.toggle("hidden", activo);
  $("main").classList.toggle("hidden", activo);
  $("go").classList.toggle("hidden", activo);
  if (!activo) return;
  $("setupTitle").textContent =
    missing.length === 2 ? "Falta preparar las herramientas" : `Falta ${missing[0]}`;
  $("setupWhere").textContent = `Se guardan en ${dir}. Solo hay que hacerlo una vez.`;
  $("setupGo").onclick = () => run("install_tools");
}

// Las versiones de yt-dlp son fechas (2026.10.26). YouTube deja de servir a las
// antiguas, así que más vale avisar antes de que falle una descarga.
const DIAS_AVISO = 75;

function edadEnDias(version) {
  const m = /^(\d{4})\.(\d{2})\.(\d{2})/.exec(version || "");
  if (!m) return null;
  const fecha = Date.UTC(+m[1], +m[2] - 1, +m[3]);
  return Math.floor((Date.now() - fecha) / 86400000);
}

function avisarSiEsViejo(version) {
  const dias = edadEnDias(version);
  // Si GitHub confirma que es la última, por vieja que sea no hay nada que hacer.
  const viejo = dias !== null && dias >= DIAS_AVISO && novedad.estado !== "al-dia";
  $("hint").classList.toggle("warn", viejo);
  $("hint").classList.toggle("hidden", !viejo);
  if (viejo) {
    const meses = Math.floor(dias / 30);
    $("hint").textContent =
      `Tu yt-dlp tiene ${meses >= 2 ? meses + " meses" : dias + " días"}. ` +
      "YouTube suele bloquear las versiones antiguas: conviene actualizarlo desde arriba.";
  }
}

async function run(cmd) {
  try {
    await invoke(cmd);
    showLog(true);
  } catch (e) {
    alert(e);
  }
}

function addAction(box, label, cmd) {
  const b = document.createElement("button");
  b.className = "link";
  b.textContent = label;
  b.onclick = () => run(cmd);
  box.appendChild(b);
}

listen("tools", (e) => showTools(e.payload));

// YouTube deja de servir a las versiones viejas de yt-dlp y el error que devuelve
// («403 Forbidden») no dice nada por sí solo. Se traduce a algo accionable.
const PISTAS = [
  [/403|Forbidden|unable to download video data|nsig extraction failed|Sign in to confirm/i,
   "YouTube ha rechazado la descarga (403). A menudo es puntual: pulsa ↻ para reintentar. Si se repite, mira arriba si hay una versión nueva de yt-dlp: YouTube bloquea las antiguas."],
  [/is not a valid URL|Unsupported URL/i,
   "Ese enlace no lo reconoce yt-dlp. Comprueba que sea la dirección completa del vídeo o de la playlist."],
  [/Private video|members-only|This video is unavailable/i,
   "El vídeo es privado, de pago o ya no existe."],
  [/No space left/i, "No queda espacio en el disco de destino."],
];

function pista(texto) {
  for (const [re, msg] of PISTAS) if (re.test(texto)) return msg;
  return "";
}

// ------------------------------------------------------------ lista de archivos

function render() {
  $("list").innerHTML = files
    .map(
      (f, i) =>
        `<li><span class="nm"></span><span class="dr"></span>
         <button class="icon" data-i="${i}" title="Quitar">✕</button></li>`
    )
    .join("");
  // El nombre va por textContent: un archivo puede llamarse "<script>".
  $("list").querySelectorAll("li").forEach((li, i) => {
    const nm = li.querySelector(".nm");
    const dr = li.querySelector(".dr");
    nm.textContent = files[i].name;
    nm.title = files[i].path;
    dr.textContent = shortPath(files[i].dir);
    dr.title = files[i].dir;
  });
  $("list").querySelectorAll(".icon").forEach((b) => {
    b.onclick = () => {
      files.splice(+b.dataset.i, 1);
      render();
    };
  });

  $("cOut").textContent = convertOut ? shortPath(convertOut) : "Junto al archivo original";
  $("cOut").title = convertOut || "El audio se guarda en la misma carpeta que el vídeo";
  $("cOutClear").classList.toggle("hidden", !convertOut);
  $("dOut").textContent = shortPath(downloadOut);
  $("dOut").title = downloadOut;
  const convirtiendo = tab === "convert";
  // Las descargas no bloquean el botón: lo que se pida con otras en marcha
  // simplemente se pone a la cola.
  const cancelable = busy && convirtiendo;
  $("go").textContent = cancelable
    ? "Cancelar"
    : convirtiendo
      ? files.length
        ? `Convertir ${files.length} archivo(s)`
        : "Convertir"
      : activas().length
        ? "Añadir a la cola"
        : "Descargar";
  $("go").classList.toggle("cancel", cancelable);
  pintarPie();

  const lossless = LOSSLESS.includes($("cFormat").value);
  $("cBitrate").disabled = lossless;
  $("dBitrate").disabled = LOSSLESS.includes($("dFormat").value);
}

async function add(paths) {
  if (!paths || !paths.length) return;
  const known = files.map((f) => f.path);
  files = await invoke("scan", { paths: [...known, ...paths] });
  render();
}

$("addFiles").onclick = async () =>
  add(await open({ multiple: true, title: "Elegir vídeos" }));

$("addFolder").onclick = async () => {
  const d = await open({ directory: true, multiple: true, title: "Elegir carpeta" });
  add(Array.isArray(d) ? d : d ? [d] : []);
};

$("cOut").onclick = async () => {
  const d = await open({ directory: true, title: "Carpeta de destino" });
  if (d) {
    convertOut = d;
    render();
  }
};

$("cOutClear").onclick = () => {
  convertOut = "";
  render();
};

$("dOut").onclick = async () => {
  const d = await open({ directory: true, title: "Carpeta de destino" });
  if (d) {
    downloadOut = d;
    render();
  }
};

$("cFormat").onchange = render;
$("dFormat").onchange = render;

$("dParallel").onchange = () => {
  localStorage.setItem("simultaneas", $("dParallel").value);
  invoke("set_simultaneas", { n: +$("dParallel").value });
};

$("dKind").onchange = () => {
  const audio = $("dKind").value === "audio";
  document.querySelectorAll(".audio-only").forEach((e) => e.classList.toggle("hidden", !audio));
  document.querySelectorAll(".video-only").forEach((e) => e.classList.toggle("hidden", audio));
};

// --------------------------------------------------------- arrastrar y soltar

// Un enlace arrastrado desde el navegador llega como una «ruta» https://…
const esEnlace = (p) => /^https?:\/\//i.test(p);

function irA(nombre) {
  document.querySelector(`.tabs button[data-tab="${nombre}"]`).click();
}

// Al arrastrar solo se aceptan enlaces de webs conocidas de vídeo y música
// (y sus subdominios). Pegar a mano sigue admitiendo cualquier web de yt-dlp.
const SITIOS = [
  "youtube.com", "youtu.be", "youtube-nocookie.com",
  "twitch.tv", "vimeo.com", "dailymotion.com",
  "soundcloud.com", "bandcamp.com", "mixcloud.com",
  "tiktok.com", "instagram.com", "facebook.com", "fb.watch",
  "x.com", "twitter.com",
  // De Spotify solo se leen los datos de cada canción para buscarla en YouTube.
  "open.spotify.com",
];

function sePuedeBajar(url) {
  try {
    const host = new URL(url).hostname.toLowerCase();
    return SITIOS.some((s) => host === s || host.endsWith("." + s));
  } catch {
    return false;
  }
}

function avisoEnlace(rechazados) {
  const webs = [...new Set(rechazados.map((u) => {
    try {
      return new URL(u).hostname.replace(/^www\./, "");
    } catch {
      return u;
    }
  }))];
  $("dropAlertTitle").textContent =
    webs.length === 1
      ? `No se puede arrastrar un enlace de ${webs[0]}`
      : `No se pueden arrastrar enlaces de ${webs.join(", ")}`;
  const alerta = $("dropAlert");
  alerta.classList.add("hidden");
  void alerta.offsetWidth; // para que la animación se repita en cada aviso
  alerta.classList.remove("hidden");
}

$("dropAlertClose").onclick = () => $("dropAlert").classList.add("hidden");

function soltarEnlaces(todos) {
  const urls = todos.filter(sePuedeBajar);
  const rechazados = todos.filter((u) => !sePuedeBajar(u));
  irA("download");
  if (rechazados.length) avisoEnlace(rechazados);
  else $("dropAlert").classList.add("hidden");
  if (!urls.length) return;
  const campo = $("url");
  const ya = campo.value.split(/\s+/).filter(Boolean);
  const nuevos = urls.filter((u) => !ya.includes(u));
  campo.value = [...ya, ...nuevos].join("\n");
  campo.focus();
}

getCurrentWebview().onDragDropEvent(({ payload }) => {
  const zona = tab === "download" ? $("url") : $("drop");
  const over = payload.type === "over" || payload.type === "enter";
  $("drop").classList.toggle("over", over && zona === $("drop"));
  $("url").classList.toggle("over", over && zona === $("url"));
  if (payload.type !== "drop") return;
  const urls = payload.paths.filter(esEnlace);
  const archivos = payload.paths.filter((p) => !esEnlace(p));
  if (urls.length) soltarEnlaces(urls);
  if (archivos.length) {
    if (!urls.length) irA("convert");
    add(archivos);
  }
});

// Si el arrastre se suelta antes de que Tauri lo recoja, el navegador interno
// intentaría abrir el enlace como una web. Lo cogemos aquí; y si aun así llega a
// intentar navegar, Rust lo bloquea y nos lo manda con «enlace-soltado».
document.addEventListener("dragover", (e) => e.preventDefault());
document.addEventListener("drop", (e) => {
  e.preventDefault();
  const dt = e.dataTransfer;
  const texto = (dt && (dt.getData("text/uri-list") || dt.getData("text/plain"))) || "";
  const urls = texto
    .split(/\s+/)
    .filter((u) => esEnlace(u));
  if (urls.length) soltarEnlaces(urls);
});
listen("enlace-soltado", ({ payload }) => soltarEnlaces([payload]));

// Sin menú contextual del navegador (recargar, inspeccionar…) salvo en los
// campos de texto, donde hace falta para pegar. Y sin atajos de recargar.
document.addEventListener("contextmenu", (e) => {
  if (!e.target.closest("textarea, input")) e.preventDefault();
});
document.addEventListener("keydown", (e) => {
  const k = e.key.toLowerCase();
  const recargar = k === "f5" || ((e.ctrlKey || e.metaKey) && k === "r");
  const inspeccionar = k === "f12" || ((e.ctrlKey || e.metaKey) && e.shiftKey && ["i", "j", "c"].includes(k));
  if (recargar || inspeccionar) e.preventDefault();
});

// ------------------------------------------------------------------ acciones

$("go").onclick = async () => {
  if (busy && tab === "convert") return invoke("cancel");
  try {
    if (tab === "convert") {
      await invoke("convert", {
        files: files.map((f) => f.path),
        format: $("cFormat").value,
        bitrate: $("cBitrate").value,
        outdir: convertOut,
      });
      lastOut = convertOut || files[0]?.dir || "";
    } else {
      // Los enlaces de Spotify tardan un momento en leerse.
      $("go").disabled = true;
      $("go").textContent = "Leyendo enlaces…";
      const r = await invoke("encolar", {
        urls: $("url").value,
        audio: $("dKind").value === "audio",
        format: $("dFormat").value,
        bitrate: $("dBitrate").value,
        height: $("dHeight").value,
        outdir: downloadOut,
      });
      // Vaciar el campo deja claro que ya está en la cola y listo para el siguiente.
      $("url").value = "";
      const avisos = [...r.avisos];
      if (r.repetidas) {
        avisos.push(r.nuevas
          ? `${r.nuevas} añadida(s). ${r.repetidas} ya estaba(n) en la cola.`
          : "Ese enlace ya está en la cola.");
      }
      if (avisos.length) alert(avisos.join("\n"));
    }
  } catch (e) {
    alert(e);
  } finally {
    $("go").disabled = false;
    render();
  }
};

$("openOut").onclick = () => revealItemInDir(lastOut).catch((e) => alert(e));

$("toggleLog").onclick = () => showLog($("log").classList.contains("hidden"));

// -------------------------------------------------------------------- eventos

listen("log", ({ payload }) => {
  const el = $("log");
  el.textContent += payload + "\n";
  el.scrollTop = el.scrollHeight;
});

listen("progress", ({ payload }) => {
  conv = payload;
  pintarPie();
});

listen("busy", ({ payload }) => {
  busy = payload;
  render();
  if (busy) {
    $("hint").classList.add("hidden");
    return;
  }
  refreshTools();
  $("openOut").classList.toggle("hidden", !lastOut);
  const msg = conv.status.includes("error") ? pista($("log").textContent) : "";
  if (msg) {
    $("hint").textContent = msg;
    $("hint").classList.remove("hidden", "warn");
    showLog(true);
  }
});

// ------------------------------------------------------------ cola de descargas

const activas = () => cola.filas.filter((f) => f.estado === "espera" || f.estado === "bajando");

const ETIQUETA = {
  espera: "En espera",
  bajando: "",
  hecho: "Hecha",
  error: "Error",
  cancelado: "Cancelada",
};

// La barra y el estado de abajo: la conversión si hay una en marcha o se está en
// su pestaña; si no, el resumen de la cola.
function pintarPie() {
  let value = conv.value;
  let status = conv.status;
  if (tab === "download" && !busy && cola.filas.length) {
    const act = activas();
    const bajando = act.filter((f) => f.estado === "bajando").length;
    const espera = act.length - bajando;
    if (act.length) {
      // Avance del lote: las terminadas cuentan como completas.
      value = cola.filas.reduce((a, f) => a + (f.estado === "bajando" ? f.valor : f.estado === "espera" ? 0 : 1), 0)
        / cola.filas.length;
      status = `${bajando} bajando` + (espera ? ` · ${espera} en espera` : "");
    } else {
      const fallos = cola.filas.filter((f) => f.estado === "error").length;
      const hechas = cola.filas.filter((f) => f.estado === "hecho").length;
      value = 1;
      status = fallos ? `${hechas} hecha(s), ${fallos} con error` : `${hechas} descarga(s) terminada(s)`;
    }
  }
  $("bar").style.width = `${Math.round(value * 100)}%`;
  $("status").textContent = status;
}

function pintarCola(v) {
  cola = v;
  if ($("dParallel").value !== String(v.max)) $("dParallel").value = String(v.max);
  $("queueBox").classList.toggle("hidden", !v.filas.length);
  const act = activas();
  $("queueSummary").textContent = `Cola · ${v.filas.length - act.length} de ${v.filas.length} terminadas`;
  $("queueCancel").classList.toggle("hidden", !act.length);
  $("queueClear").classList.toggle("hidden", act.length === v.filas.length);

  const ul = $("queue");
  ul.innerHTML = "";
  for (const f of v.filas) {
    const li = document.createElement("li");
    li.className = f.estado;
    li.dataset.id = f.id;
    li.innerHTML =
      `<div class="q-main"><span class="nm"></span><span class="q-txt"></span>` +
      `<div class="q-bar"><div></div></div><span class="q-hint"></span></div>`;
    // Todo por textContent: un título de vídeo puede llevar cualquier cosa.
    li.querySelector(".nm").textContent = f.titulo || f.url;
    li.querySelector(".nm").title = `${f.url}\n→ ${f.dir}`;
    pintarAvance(li, f);
    if (f.estado === "error") {
      const p = pista(f.error) || f.error.split("\n").filter(Boolean).pop() || "";
      li.querySelector(".q-hint").textContent = p;
      li.querySelector(".q-hint").title = f.error;
    }
    const botones = [];
    if (f.estado === "hecho") botones.push(["📂", "Mostrar carpeta", () => revealItemInDir(f.dir).catch((e) => alert(e))]);
    if (f.estado === "error" || f.estado === "cancelado")
      botones.push(["↻", "Reintentar", () => invoke("reintentar_descarga", { id: f.id }).catch((e) => alert(e))]);
    if (f.estado === "espera" || f.estado === "bajando")
      botones.push(["✕", "Cancelar", () => invoke("cancelar_descarga", { id: f.id })]);
    for (const [txt, title, fn] of botones) {
      const b = document.createElement("button");
      b.className = "icon";
      b.textContent = txt;
      b.title = title;
      b.onclick = fn;
      li.appendChild(b);
    }
    ul.appendChild(li);
  }
  render();
}

function pintarAvance(li, f) {
  li.querySelector(".q-txt").textContent = ETIQUETA[f.estado] || f.texto;
  li.querySelector(".q-bar div").style.width = `${Math.round(f.valor * 100)}%`;
}

$("queueClear").onclick = () => invoke("limpiar_cola");
$("queueCancel").onclick = () => {
  for (const f of activas()) invoke("cancelar_descarga", { id: f.id });
};

listen("cola", ({ payload }) => pintarCola(payload));

// El progreso llega muchas veces por segundo: se actualiza solo esa fila en vez
// de repintar la lista entera.
listen("cola-progreso", ({ payload }) => {
  const f = cola.filas.find((x) => x.id === payload.id);
  if (!f || f.estado !== "bajando") return;
  f.valor = payload.valor;
  f.texto = payload.texto;
  const li = $("queue").querySelector(`li[data-id="${payload.id}"]`);
  if (li) pintarAvance(li, f);
  pintarPie();
});
