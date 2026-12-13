//! Cola de descargas: decide qué arranca, cuántas van a la vez y en qué estado
//! está cada una. No lanza procesos ni sabe nada de Tauri, así que se puede
//! probar entera sin red ni ventana. `T` es lo que hace falta para lanzar la
//! descarga; dos peticiones iguales no pueden estar activas a la vez.

use serde::Serialize;

/// Máximo de descargas simultáneas que se permite elegir. Más de esto no baja
/// más rápido: YouTube limita por conexión y empieza a devolver errores.
pub const MAX_SIMULTANEAS: usize = 4;

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Estado {
    Espera,
    Bajando,
    Hecho,
    Error,
    Cancelado,
}

impl Estado {
    fn activo(self) -> bool {
        matches!(self, Estado::Espera | Estado::Bajando)
    }
}

/// Lo que ve la interfaz de cada descarga.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Fila {
    pub id: u64,
    pub url: String,
    pub dir: String,
    /// Nombre de la playlist o del vídeo en cuanto yt-dlp lo dice; vacío hasta entonces.
    pub titulo: String,
    pub estado: Estado,
    /// Avance de 0 a 1 de esta descarga (de la playlist entera si lo es).
    pub valor: f64,
    pub texto: String,
    /// Últimas líneas de la salida si falló, para traducir el error a algo útil.
    pub error: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct Vista {
    pub max: usize,
    pub filas: Vec<Fila>,
}

/// Qué tiene que hacer quien llama tras pedir cancelar.
#[derive(Debug, PartialEq, Eq)]
pub enum Cancelar {
    /// No estaba activa: nada que hacer.
    Nada,
    /// Estaba esperando y ya no arrancará.
    Quitada,
    /// Está bajando: hay que matar su proceso.
    Matar,
}

struct Item<T> {
    fila: Fila,
    tarea: T,
    /// Se pidió cancelar mientras bajaba: acabe como acabe, cuenta como cancelada.
    cancelando: bool,
}

pub struct Cola<T> {
    items: Vec<Item<T>>,
    siguiente: u64,
    max: usize,
}

impl<T: Clone + PartialEq> Cola<T> {
    pub fn new(max: usize) -> Self {
        Self {
            items: Vec::new(),
            siguiente: 1,
            max: max.clamp(1, MAX_SIMULTANEAS),
        }
    }

    pub fn set_max(&mut self, n: usize) {
        self.max = n.clamp(1, MAX_SIMULTANEAS);
    }

    fn item(&mut self, id: u64) -> Option<&mut Item<T>> {
        self.items.iter_mut().find(|i| i.fila.id == id)
    }

    fn repetida(&self, tarea: &T) -> bool {
        self.items
            .iter()
            .any(|i| i.fila.estado.activo() && i.tarea == *tarea)
    }

    /// Añade una descarga al final. Rechaza la misma petición si ya está en
    /// marcha: dos yt-dlp escribiendo el mismo archivo se pisan.
    pub fn add(&mut self, url: &str, dir: &str, tarea: T) -> Result<u64, String> {
        if self.repetida(&tarea) {
            return Err(format!("{url} ya está en la cola"));
        }
        let id = self.siguiente;
        self.siguiente += 1;
        self.items.push(Item {
            fila: Fila {
                id,
                url: url.into(),
                dir: dir.into(),
                titulo: String::new(),
                estado: Estado::Espera,
                valor: 0.0,
                texto: "En espera".into(),
                error: String::new(),
            },
            tarea,
            cancelando: false,
        });
        Ok(id)
    }

    /// Marca como «bajando» las que caben según el límite, por orden de llegada,
    /// y las devuelve para que quien llama lance sus procesos.
    pub fn arrancar(&mut self) -> Vec<(u64, T)> {
        let mut libres = self.max.saturating_sub(self.en_curso());
        let mut out = Vec::new();
        for it in self.items.iter_mut() {
            if libres == 0 {
                break;
            }
            if it.fila.estado == Estado::Espera {
                it.fila.estado = Estado::Bajando;
                it.fila.texto = "Empezando…".into();
                out.push((it.fila.id, it.tarea.clone()));
                libres -= 1;
            }
        }
        out
    }

    pub fn progreso(&mut self, id: u64, valor: f64, texto: String) {
        if let Some(it) = self.item(id) {
            if it.fila.estado == Estado::Bajando && !it.cancelando {
                it.fila.valor = valor.clamp(0.0, 1.0);
                it.fila.texto = texto;
            }
        }
    }

    /// El nombre de una playlist manda sobre el de sus vídeos; el de un vídeo
    /// suelto sólo se pone si aún no había ninguno.
    pub fn titulo(&mut self, id: u64, titulo: String, manda: bool) {
        if let Some(it) = self.item(id) {
            if manda || it.fila.titulo.is_empty() {
                it.fila.titulo = titulo;
            }
        }
    }

    /// Cierra una descarga que estaba bajando con el resultado de su proceso.
    pub fn terminar(&mut self, id: u64, res: Result<(), String>) {
        let Some(it) = self.item(id) else {
            return;
        };
        if it.fila.estado != Estado::Bajando {
            return;
        }
        if it.cancelando {
            it.fila.estado = Estado::Cancelado;
            it.fila.texto = "Cancelada".into();
            return;
        }
        match res {
            Ok(()) => {
                it.fila.estado = Estado::Hecho;
                it.fila.valor = 1.0;
                it.fila.texto = "Hecha".into();
            }
            Err(e) => {
                it.fila.estado = Estado::Error;
                it.fila.texto = "Error".into();
                it.fila.error = e;
            }
        }
    }

    pub fn cancelar(&mut self, id: u64) -> Cancelar {
        let Some(it) = self.item(id) else {
            return Cancelar::Nada;
        };
        match it.fila.estado {
            Estado::Espera => {
                it.fila.estado = Estado::Cancelado;
                it.fila.texto = "Cancelada".into();
                Cancelar::Quitada
            }
            Estado::Bajando => {
                it.cancelando = true;
                it.fila.texto = "Cancelando…".into();
                Cancelar::Matar
            }
            _ => Cancelar::Nada,
        }
    }

    /// Si se pidió cancelar una descarga que está arrancando: su proceso puede
    /// haber nacido justo después de que se intentara matarlo.
    pub fn cancelando(&self, id: u64) -> bool {
        self.items.iter().any(|i| i.fila.id == id && i.cancelando)
    }

    /// Vuelve a poner en espera una que falló o se canceló.
    pub fn reintentar(&mut self, id: u64) -> Result<(), String> {
        let pos = self
            .items
            .iter()
            .position(|i| i.fila.id == id)
            .ok_or("Esa descarga ya no está en la lista")?;
        if !matches!(
            self.items[pos].fila.estado,
            Estado::Error | Estado::Cancelado
        ) {
            return Ok(());
        }
        if self.repetida(&self.items[pos].tarea) {
            return Err("Ese enlace ya está otra vez en la cola".into());
        }
        let it = &mut self.items[pos];
        it.cancelando = false;
        it.fila.estado = Estado::Espera;
        it.fila.valor = 0.0;
        it.fila.texto = "En espera".into();
        it.fila.error.clear();
        Ok(())
    }

    /// Quita de la lista las terminadas, con error o canceladas.
    pub fn limpiar(&mut self) {
        self.items.retain(|i| i.fila.estado.activo());
    }

    pub fn en_curso(&self) -> usize {
        self.items
            .iter()
            .filter(|i| i.fila.estado == Estado::Bajando)
            .count()
    }

    pub fn vista(&self) -> Vista {
        Vista {
            max: self.max,
            filas: self.items.iter().map(|i| i.fila.clone()).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cola(max: usize, n: usize) -> Cola<String> {
        let mut c = Cola::new(max);
        for i in 0..n {
            c.add(&format!("https://x/{i}"), "/out", format!("t{i}"))
                .unwrap();
        }
        c
    }

    fn estados(c: &Cola<String>) -> Vec<Estado> {
        c.vista().filas.iter().map(|f| f.estado).collect()
    }

    #[test]
    fn arranca_solo_las_que_caben_y_por_orden() {
        let mut c = cola(2, 4);
        let ids: Vec<u64> = c.arrancar().into_iter().map(|(id, _)| id).collect();
        assert_eq!(ids, [1, 2]);
        assert!(c.arrancar().is_empty(), "no hay hueco hasta que acabe una");
        use Estado::*;
        assert_eq!(estados(&c), [Bajando, Bajando, Espera, Espera]);
    }

    #[test]
    fn con_una_a_la_vez_es_una_cola_normal() {
        let mut c = cola(1, 3);
        assert_eq!(c.arrancar().len(), 1);
        c.terminar(1, Ok(()));
        let siguiente = c.arrancar();
        assert_eq!(siguiente, [(2, "t1".to_string())]);
        assert_eq!(c.en_curso(), 1);
    }

    #[test]
    fn al_terminar_una_entra_la_siguiente() {
        let mut c = cola(2, 3);
        c.arrancar();
        c.terminar(2, Err("código 1".into()));
        assert_eq!(c.arrancar(), [(3, "t2".to_string())]);
        let f = &c.vista().filas[1];
        assert_eq!(f.estado, Estado::Error);
        assert_eq!(f.error, "código 1");
    }

    #[test]
    fn subir_el_limite_arranca_mas() {
        let mut c = cola(1, 3);
        c.arrancar();
        c.set_max(3);
        assert_eq!(c.arrancar().len(), 2);
        c.set_max(99);
        assert_eq!(c.vista().max, MAX_SIMULTANEAS);
        c.set_max(0);
        assert_eq!(c.vista().max, 1);
    }

    #[test]
    fn cancelar_una_en_espera_hace_que_no_arranque() {
        let mut c = cola(1, 2);
        c.arrancar();
        assert_eq!(c.cancelar(2), Cancelar::Quitada);
        c.terminar(1, Ok(()));
        assert!(c.arrancar().is_empty());
        assert_eq!(estados(&c), [Estado::Hecho, Estado::Cancelado]);
    }

    #[test]
    fn cancelar_una_que_baja_cuenta_como_cancelada_aunque_falle() {
        let mut c = cola(1, 1);
        c.arrancar();
        assert_eq!(c.cancelar(1), Cancelar::Matar);
        assert!(c.cancelando(1));
        // Al matar el proceso sale con error: no debe mostrarse como fallo.
        c.terminar(1, Err("código -1".into()));
        let f = &c.vista().filas[0];
        assert_eq!(f.estado, Estado::Cancelado);
        assert!(f.error.is_empty());
        assert_eq!(c.cancelar(1), Cancelar::Nada);
    }

    #[test]
    fn no_deja_encolar_dos_veces_lo_mismo() {
        let mut c = cola(2, 1);
        assert!(c.add("https://x/0", "/out", "t0".into()).is_err());
        c.arrancar();
        c.terminar(1, Ok(()));
        assert!(
            c.add("https://x/0", "/out", "t0".into()).is_ok(),
            "una vez terminada se puede volver a bajar"
        );
    }

    #[test]
    fn reintentar_vuelve_a_ponerla_en_espera() {
        let mut c = cola(1, 1);
        c.arrancar();
        c.progreso(1, 0.5, "50%".into());
        c.terminar(1, Err("403".into()));
        c.reintentar(1).unwrap();
        let f = &c.vista().filas[0];
        assert_eq!(f.estado, Estado::Espera);
        assert_eq!(f.valor, 0.0);
        assert!(f.error.is_empty());
        assert_eq!(c.arrancar().len(), 1);
        // Una que está bajando no se reintenta.
        c.reintentar(1).unwrap();
        assert_eq!(c.en_curso(), 1);
    }

    #[test]
    fn no_reintenta_si_ya_se_encolo_otra_igual() {
        let mut c = cola(1, 1);
        c.cancelar(1);
        c.add("https://x/0", "/out", "t0".into()).unwrap();
        assert!(c.reintentar(1).is_err());
    }

    #[test]
    fn limpiar_deja_solo_las_activas() {
        let mut c = cola(2, 4);
        c.arrancar();
        c.terminar(1, Ok(()));
        c.cancelar(4);
        c.limpiar();
        let ids: Vec<u64> = c.vista().filas.iter().map(|f| f.id).collect();
        assert_eq!(ids, [2, 3]);
    }

    #[test]
    fn titulo_de_playlist_manda_sobre_el_del_video() {
        let mut c = cola(1, 1);
        c.titulo(1, "Vídeo".into(), false);
        c.titulo(1, "Otro vídeo".into(), false);
        assert_eq!(c.vista().filas[0].titulo, "Vídeo");
        c.titulo(1, "Mi lista".into(), true);
        c.titulo(1, "Vídeo 2".into(), false);
        assert_eq!(c.vista().filas[0].titulo, "Mi lista");
    }

    #[test]
    fn el_progreso_no_se_sale_de_rango_ni_pisa_lo_terminado() {
        let mut c = cola(1, 1);
        c.arrancar();
        c.progreso(1, 1.7, "x".into());
        assert_eq!(c.vista().filas[0].valor, 1.0);
        c.terminar(1, Ok(()));
        c.progreso(1, 0.2, "tarde".into());
        assert_eq!(c.vista().filas[0].texto, "Hecha");
    }
}
