//! Language of the desktop app and the notifications. The CLI, the logs and
//! everything sent between devices stay in English: error messages travel
//! and are stored in English, and [`message`] translates them when shown.

use std::borrow::Cow;
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

/// The `language` setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Language {
    /// Follow the operating system; English if it isn't one of ours.
    #[default]
    #[serde(rename = "system")]
    System,
    #[serde(rename = "en")]
    English,
    #[serde(rename = "es")]
    Spanish,
}

impl Language {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::English => "en",
            Self::Spanish => "es",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "" | "system" => Some(Self::System),
            "en" | "english" => Some(Self::English),
            "es" | "spanish" | "español" => Some(Self::Spanish),
            _ => None,
        }
    }

    pub fn resolve(self) -> Lang {
        match self {
            Self::System => sys_locale::get_locale().map_or(Lang::En, |l| Lang::from_locale(&l)),
            Self::English => Lang::En,
            Self::Spanish => Lang::Es,
        }
    }
}

/// A language the texts are written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    En,
    Es,
}

impl Lang {
    /// From a locale such as `es-CL`, `es_ES.UTF-8` or `en-US`.
    fn from_locale(locale: &str) -> Self {
        let language = locale.split(['-', '_', '.', '@']).next().unwrap_or("");
        if language.eq_ignore_ascii_case("es") {
            Self::Es
        } else {
            Self::En
        }
    }
}

static SPANISH: AtomicBool = AtomicBool::new(false);

thread_local! {
    static FORCED: Cell<Option<Lang>> = const { Cell::new(None) };
}

/// Sets this process's language. English until then.
pub fn set(language: Language) {
    SPANISH.store(language.resolve() == Lang::Es, Ordering::Relaxed);
}

/// The language to show texts in.
pub fn current() -> Lang {
    match FORCED.get() {
        Some(lang) => lang,
        None if SPANISH.load(Ordering::Relaxed) => Lang::Es,
        None => Lang::En,
    }
}

/// `en` or `es`, whichever is current.
pub fn pick<T>(en: T, es: T) -> T {
    match current() {
        Lang::En => en,
        Lang::Es => es,
    }
}

/// Runs `f` in `lang`, on this thread only, so that tests running at the same
/// time don't change each other's language.
#[doc(hidden)]
pub fn with<T>(lang: Lang, f: impl FnOnce() -> T) -> T {
    let before = FORCED.replace(Some(lang));
    let out = f();
    FORCED.set(before);
    out
}

/// A transfer's name, which says `folder/ + 2 more` when it has several
/// parts (see `manifest::make_label`).
pub fn label(label: &str) -> Cow<'_, str> {
    if current() == Lang::Es
        && let Some((first, rest)) = label.rsplit_once(" + ")
        && let Some(n) = rest.strip_suffix(" more")
        && !n.is_empty()
        && n.bytes().all(|b| b.is_ascii_digit())
    {
        return format!("{first} + {n} más").into();
    }
    label.into()
}

/// An error, note or notice of the service in the current language. What has
/// no translation (technical details, the system's own errors) is returned as
/// it is.
pub fn message(msg: &str) -> Cow<'_, str> {
    match current() {
        Lang::En => msg.into(),
        Lang::Es => translate(msg, ES),
    }
}

fn translate<'a>(msg: &'a str, table: &[(&str, &str)]) -> Cow<'a, str> {
    for (from, to) in table {
        let Some(parts) = matches(msg, from) else {
            continue;
        };
        let mut out = (*to).to_owned();
        // From the last one, so that a value holding "{0}" is left alone.
        for i in (0..parts.len()).rev() {
            let (value, nested) = parts[i];
            let value = if nested {
                translate(value, table)
            } else {
                value.into()
            };
            if let Some(at) = to.find(&format!("{{{i}}}")) {
                // Values are placed in order: see the test on templates.
                out.replace_range(at..at + 3, &value);
            }
        }
        return out.into();
    }
    msg.into()
}

/// What stands for each `{}` and `{m}` of `template` in `msg`, and whether it
/// is itself a message (`{m}`). `None` if the whole of `msg` doesn't match.
fn matches<'a>(msg: &'a str, template: &str) -> Option<Vec<(&'a str, bool)>> {
    let mut out = Vec::new();
    let (first, mut template) = split_placeholder(template);
    let mut msg = msg.strip_prefix(first)?;
    while let Some((nested, rest)) = template {
        let (literal, next) = split_placeholder(rest);
        let end = if next.is_none() {
            // The last piece must be the end of the message.
            msg.strip_suffix(literal)?.len()
        } else {
            msg.find(literal)?
        };
        out.push((&msg[..end], nested));
        msg = &msg[end + literal.len()..];
        template = next;
    }
    msg.is_empty().then_some(out)
}

/// The text before the first placeholder; then whether it is `{m}`, and the
/// text after it.
fn split_placeholder(s: &str) -> (&str, Option<(bool, &str)>) {
    let at = [("{}", false), ("{m}", true)]
        .into_iter()
        .filter_map(|(mark, nested)| s.find(mark).map(|at| (at, mark, nested)))
        .min();
    match at {
        Some((at, mark, nested)) => (&s[..at], Some((nested, &s[at + mark.len()..]))),
        None => (s, None),
    }
}

/// English messages and their Spanish. `{}` is a value and `{m}` another
/// message; `{0}`, `{1}`… place them, in the same order. The first match wins,
/// so a message that contains others goes first.
const ES: &[(&str, &str)] = &[
    // Wrappers.
    ("{m}; retrying", "{0}; reintentando"),
    ("{m}; downloading it again", "{0}; se descarga de nuevo"),
    (
        "{m}. Gave up after {} attempts; check the disk and network, then retry",
        "{0}. Se abandonó tras {1} intentos; revisa el disco y la red, y vuelve a intentarlo",
    ),
    (
        "{m}. Free up space or choose another folder",
        "{0}. Libera espacio o elige otra carpeta",
    ),
    (
        "{m}. Make sure Gigapair is running on the other device and the code is less than 10 minutes old",
        "{0}. Comprueba que Gigapair esté abierto en el otro dispositivo y que el código tenga menos de 10 minutos",
    ),
    (
        "the transfer failed on the receiving device: {m}",
        "la transferencia falló en el dispositivo que recibe: {0}",
    ),
    (
        "the transfer failed on the sending device: {m}",
        "la transferencia falló en el dispositivo que envía: {0}",
    ),
    ("Failed on {}: {m}", "Falló en {0}: {1}"),
    ("Rejected {} from {}: {m}", "Se rechazó {0} de {1}: {2}"),
    (
        "could not reach the other device: {m}",
        "no se pudo conectar con el otro dispositivo: {0}",
    ),
    ("connection error: {m}", "error de conexión: {0}"),
    ("invalid offer: {m}", "oferta no válida: {0}"),
    ("nothing to send: {m}", "no hay nada que enviar: {0}"),
    ("hashing failed: {m}", "falló el cálculo de los hashes: {0}"),
    // Notes of a transfer.
    ("Computing BLAKE3 hashes", "Calculando los hashes BLAKE3"),
    ("Waiting for {} to accept", "Esperando a que {0} acepte"),
    ("Accepted; waiting for {}", "Aceptada; esperando a {0}"),
    (
        "Waiting for {} to come online",
        "Esperando a que {0} se conecte",
    ),
    ("Waiting for {} to verify", "Esperando a que {0} verifique"),
    (
        "Waiting for other transfers to finish",
        "Esperando a que terminen otras transferencias",
    ),
    ("Waiting for {}", "Esperando a {0}"),
    ("Paused by {}", "Pausada por {0}"),
    ("Connecting to {}", "Conectando con {0}"),
    ("Verifying {}", "Verificando {0}"),
    ("Connection to {} lost", "Se perdió la conexión con {0}"),
    (
        "No direct connection to {} (direct only is on)",
        "Sin conexión directa con {0} (está activado \"Solo conexiones directas\")",
    ),
    (
        "the sending device only allows direct connections and none could be made",
        "el dispositivo que envía solo permite conexiones directas y no se logró ninguna",
    ),
    // How a transfer ended.
    ("Rejected", "Rechazada"),
    ("Rejected by {}", "Rechazada por {0}"),
    ("Cancelled by {}", "Cancelada por {0}"),
    (
        "Not enough free space in {}: needs {}, only {} free on {}",
        "No hay espacio suficiente en {0}: se necesitan {1} y solo hay {2} libres en {3}",
    ),
    (
        "Not enough free space in {}: needs {}, only {} free",
        "No hay espacio suficiente en {0}: se necesitan {1} y solo hay {2} libres",
    ),
    (
        "{} no longer has this device as a contact; pair again",
        "{0} ya no tiene este dispositivo como contacto; vuelvan a vincularse",
    ),
    (
        "{} no longer has this transfer",
        "{0} ya no tiene esta transferencia",
    ),
    (
        "{} changed or was removed after it was offered; send it again",
        "{0} cambió o se eliminó después de ofrecerlo; envíalo de nuevo",
    ),
    (
        "{} changed while it was being read; send it again once it is no longer being written",
        "{0} cambió mientras se leía; envíalo de nuevo cuando ya no se esté escribiendo",
    ),
    (
        "Block {} of {} failed BLAKE3 verification",
        "El bloque {0} de {1} no pasó la verificación BLAKE3",
    ),
    (
        "{} has the wrong size on disk",
        "{0} tiene un tamaño incorrecto en el disco",
    ),
    (
        "{} failed the final BLAKE3 check",
        "{0} no pasó la verificación BLAKE3 final",
    ),
    (
        "could not move {} into place: {}",
        "no se pudo mover {0} a su lugar: {1}",
    ),
    (
        "could not write to {}: {}",
        "no se pudo escribir en {0}: {1}",
    ),
    ("could not write {}: {}", "no se pudo escribir {0}: {1}"),
    ("could not read {}: {m}", "no se pudo leer {0}: {1}"),
    (
        "could not create folders: {}",
        "no se pudieron crear las carpetas: {0}",
    ),
    ("could not create {}: {}", "no se pudo crear {0}: {1}"),
    (
        "the sender cancelled this transfer",
        "quien envía canceló esta transferencia",
    ),
    (
        "the sender paused this transfer",
        "quien envía pausó esta transferencia",
    ),
    (
        "this transfer was rejected",
        "esta transferencia fue rechazada",
    ),
    (
        "this transfer is already complete",
        "esta transferencia ya está completa",
    ),
    (
        "this device is not paired with you; pair again to send files",
        "este dispositivo no está vinculado contigo; vuelvan a vincularse para enviar archivos",
    ),
    ("unknown error", "error desconocido"),
    ("unknown transfer", "transferencia desconocida"),
    // Sending.
    ("{} does not exist", "{0} no existe"),
    (
        "a folder with a name is needed, not a drive root",
        "se necesita una carpeta con nombre, no la raíz de un disco",
    ),
    (
        "choose at least one file or folder",
        "elige al menos un archivo o carpeta",
    ),
    // Answering and handling transfers.
    (
        "this request was already answered ({})",
        "esta solicitud ya fue respondida",
    ),
    (
        "this request was already answered",
        "esta solicitud ya fue respondida",
    ),
    (
        "choose an absolute destination folder",
        "elige una carpeta de destino con su ruta completa",
    ),
    (
        "this transfer has already finished",
        "esta transferencia ya terminó",
    ),
    (
        "accept or reject this request first",
        "primero acepta o rechaza esta solicitud",
    ),
    ("no such transfer", "esa transferencia no existe"),
    ("no such incoming transfer", "esa transferencia no existe"),
    (
        "the original files are not known",
        "no se conocen los archivos originales",
    ),
    (
        "ask the sender to send it again",
        "pide a quien envía que la envíe de nuevo",
    ),
    (
        "this transfer hasn't finished; cancel it first, then remove it",
        "esta transferencia no ha terminado; cancélala primero y luego quítala",
    ),
    (
        "only the sending device decides about the relay, while the transfer is unfinished",
        "solo el dispositivo que envía decide sobre el relay, mientras la transferencia no haya terminado",
    ),
    // Pairing and contacts.
    (
        "this is not a Gigapair pairing code; copy the whole code (it starts with \"{}-\")",
        "este no es un código de vinculación de Gigapair; copia el código completo (empieza con \"{0}-\")",
    ),
    (
        "this pairing code was made by a newer version of Gigapair; update Gigapair on this device",
        "este código se creó con una versión más nueva de Gigapair; actualiza Gigapair en este dispositivo",
    ),
    (
        "this is this device's own pairing code; paste it on the other device",
        "este es el código de este mismo dispositivo; pégalo en el otro",
    ),
    (
        "the pairing code expired or was already used; create a new one on the other device",
        "el código expiró o ya se usó; crea uno nuevo en el otro dispositivo",
    ),
    (
        "this pairing request expired or was already answered; pair again",
        "esta solicitud de vinculación expiró o ya fue respondida; vuelvan a vincularse",
    ),
    (
        "no such pairing request",
        "esa solicitud de vinculación no existe",
    ),
    ("give the contact a name", "ponle un nombre al contacto"),
    ("the name can't be empty", "el nombre no puede quedar vacío"),
    (
        "another contact is already called {}; choose another name",
        "otro contacto ya se llama {0}; elige otro nombre",
    ),
    (
        "contact could not be saved",
        "no se pudo guardar el contacto",
    ),
    (
        "A contact removed you; transfers with that device were cancelled",
        "Un contacto te eliminó; se cancelaron las transferencias con ese dispositivo",
    ),
    (
        "unexpected answer from the other device",
        "respuesta inesperada del otro dispositivo",
    ),
    (
        "unexpected answer from the sender",
        "respuesta inesperada de quien envía",
    ),
    (
        "the other device runs an incompatible version of Gigapair (protocol {}, this device {}); update both devices to the same version",
        "el otro dispositivo usa una versión incompatible de Gigapair (protocolo {0}, este dispositivo {1}); actualiza ambos a la misma versión",
    ),
    // Settings.
    (
        "invalid value {} for {}: {m}",
        "valor no válido {0} para {1}: {2}",
    ),
    (
        "use a full URL such as https://relay.example.com",
        "usa una URL completa, como https://relay.example.com",
    ),
    // The service.
    (
        "the Gigapair service is not running. Start it with `gigapair service start` or run `gigapaird`",
        "el servicio de Gigapair no está en marcha. Inícialo con `gigapair service start` o ejecuta `gigapaird`",
    ),
    (
        "the service closed the connection",
        "el servicio cerró la conexión",
    ),
    (
        "unexpected reply from the service",
        "respuesta inesperada del servicio",
    ),
    (
        "the running Gigapair service (v{}) is not compatible with this client; restart the service so both use the same version",
        "el servicio de Gigapair en marcha (v{0}) no es compatible con esta app; reinicia el servicio para que ambos usen la misma versión",
    ),
    (
        "the running Gigapair service (v{}) is older than this program (v{}) and restarting it didn't help: an old gigapaird is still installed. Install Gigapair again so all its programs have the same version",
        "el servicio de Gigapair en marcha (v{0}) es más antiguo que esta app (v{1}) y reiniciarlo no bastó: sigue instalado un gigapaird antiguo. Instala Gigapair de nuevo para que todos sus programas tengan la misma versión",
    ),
    (
        "the running Gigapair service ({}) doesn't support this; it is older than the program that asked. Restart it so the newer version runs: `gigapair service stop`, then open Gigapair again (or `gigapair service start`)",
        "el servicio de Gigapair en marcha ({0}) no admite esto; es más antiguo que la app. Reinícialo para usar la versión nueva: `gigapair service stop` y abre Gigapair de nuevo (o `gigapair service start`)",
    ),
    // Updates.
    (
        "could not reach GitHub to check for updates ({}); check the internet connection and try again",
        "no se pudo conectar con GitHub para buscar actualizaciones ({0}); revisa la conexión a internet y vuelve a intentarlo",
    ),
    (
        "GitHub answered {} when asked for releases; try again later or see {}",
        "GitHub respondió {0} al pedirle las versiones; vuelve a intentarlo más tarde o mira {1}",
    ),
    (
        "could not read GitHub's list of releases ({}); try again later or see {}",
        "no se pudo leer la lista de versiones de GitHub ({0}); vuelve a intentarlo más tarde o mira {1}",
    ),
    (
        "there is no update that can be installed from here; download it from {}",
        "no hay una actualización que se pueda instalar desde aquí; descárgala de {0}",
    ),
    (
        "could not download the update ({}); check the internet connection and try again",
        "no se pudo descargar la actualización ({0}); revisa la conexión a internet y vuelve a intentarlo",
    ),
    (
        "the downloaded update is damaged or isn't the published file, so it was deleted; try again or download it from {}",
        "la actualización descargada está dañada o no es el archivo publicado, así que se eliminó; vuelve a intentarlo o descárgala de {0}",
    ),
    (
        "could not save the update in {}: {}",
        "no se pudo guardar la actualización en {0}: {1}",
    ),
    (
        "could not start the installer: {}",
        "no se pudo iniciar el instalador: {0}",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn es(msg: &str) -> String {
        with(Lang::Es, || message(msg).into_owned())
    }

    #[test]
    fn system_locales() {
        for l in ["es", "es-CL", "es_ES.UTF-8", "ES-419", "es@euro"] {
            assert_eq!(Lang::from_locale(l), Lang::Es, "{l}");
        }
        for l in ["en-US", "C", "", "est-EE", "pt-BR"] {
            assert_eq!(Lang::from_locale(l), Lang::En, "{l}");
        }
        assert_eq!(Language::Spanish.resolve(), Lang::Es);
        for l in [Language::System, Language::English, Language::Spanish] {
            assert_eq!(Language::parse(l.as_str()), Some(l));
        }
    }

    #[test]
    fn messages_in_spanish() {
        assert_eq!(es("Rejected by Ana"), "Rechazada por Ana");
        assert_eq!(
            es("Connection to Ana lost; retrying"),
            "Se perdió la conexión con Ana; reintentando"
        );
        assert_eq!(
            es("Failed on Ana: could not write /x/a.bin: disk full"),
            "Falló en Ana: no se pudo escribir /x/a.bin: disk full"
        );
        assert_eq!(
            es("Verifying a.bin (1/2) 40%"),
            "Verificando a.bin (1/2) 40%"
        );
        // A name is never translated, nor taken for a placeholder.
        assert_eq!(
            es("Waiting for {1} to accept"),
            "Esperando a que {1} acepte"
        );
        assert_eq!(
            es("Block 3 of {0} failed BLAKE3 verification; downloading it again"),
            "El bloque 3 de {0} no pasó la verificación BLAKE3; se descarga de nuevo"
        );
        assert_eq!(es("os error 5"), "os error 5");
        assert_eq!(with(Lang::En, || message("Rejected")), "Rejected");
    }

    /// The errors with a type, as they are really written.
    #[test]
    fn typed_errors_have_spanish() {
        use crate::{ipc::IpcError, manifest::ScanError, pairing::CodeError, update::UpdateError};
        let s = String::new;
        let errors = [
            crate::wire::WireError::Incompatible { peer: 2, ours: 1 }.to_string(),
            IpcError::NotRunning.to_string(),
            IpcError::Closed.to_string(),
            IpcError::Unexpected.to_string(),
            IpcError::Incompatible { service: s() }.to_string(),
            IpcError::Outdated {
                service: s(),
                client: s(),
            }
            .to_string(),
            CodeError::Format.to_string(),
            CodeError::Version.to_string(),
            ScanError::NotFound("x".into()).to_string(),
            UpdateError::Network(s()).to_string(),
            UpdateError::Status {
                status: 500,
                url: s(),
            }
            .to_string(),
            UpdateError::Parse {
                error: s(),
                url: s(),
            }
            .to_string(),
            UpdateError::NotInstallable(s()).to_string(),
            UpdateError::Download(s()).to_string(),
            UpdateError::Damaged(s()).to_string(),
            UpdateError::Save {
                path: "x".into(),
                source: std::io::ErrorKind::Other.into(),
            }
            .to_string(),
            UpdateError::Start(std::io::ErrorKind::Other.into()).to_string(),
            crate::api::unknown_request("1"),
            crate::config::Config::default()
                .set("relay_url", "x y")
                .unwrap_err()
                .to_string(),
        ];
        for e in errors {
            assert_ne!(es(&e), e, "no Spanish for this error");
        }
    }

    /// Every English text here still exists in the code: a message reworded
    /// there would silently lose its translation.
    #[test]
    fn templates_match_the_code() {
        let code = [
            include_str!("engine/mod.rs"),
            include_str!("engine/api.rs"),
            include_str!("engine/net.rs"),
            include_str!("engine/pair.rs"),
            include_str!("engine/recv.rs"),
            include_str!("engine/send.rs"),
            include_str!("api.rs"),
            include_str!("config.rs"),
            include_str!("ipc.rs"),
            include_str!("manifest.rs"),
            include_str!("pairing.rs"),
            include_str!("update.rs"),
            include_str!("wire.rs"),
        ]
        .concat()
        .replace("\\\"", "\"");
        for (en, to) in ES {
            let mut rest = Some((false, *en));
            let mut n = 0;
            while let Some((_, text)) = rest {
                let (literal, next) = split_placeholder(text);
                // The receiver adds its name to its reason (`{reason} on {}`).
                let literal = literal.strip_suffix(" on ").unwrap_or(literal);
                assert!(code.contains(literal), "{en:?}: {literal:?} is gone");
                n += usize::from(next.is_some());
                rest = next;
            }
            // Placeholders in Spanish are used at most once, in order.
            let at: Vec<usize> = (0..n)
                .filter_map(|i| to.find(&format!("{{{i}}}")))
                .collect();
            assert!(at.is_sorted(), "{to:?}");
        }
    }

    #[test]
    fn labels() {
        let es = |l: &str| with(Lang::Es, || label(l).into_owned());
        assert_eq!(es("fotos/ + 2 more"), "fotos/ + 2 más");
        assert_eq!(es("a + b more"), "a + b more");
        assert_eq!(
            with(Lang::En, || label("a + 2 more").into_owned()),
            "a + 2 more"
        );
    }
}
