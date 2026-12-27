//! User-facing text of the app, in English and Spanish. Messages that come
//! from the service are translated by `gigapair_core::lang::message`.

use gigapair_core::api;
use gigapair_core::lang::pick;
use gigapair_core::types::{Direction, TransferStatus, format_bytes, format_duration};

/// `name: "English", "Spanish";` makes a function `name()` that gives the
/// text in the current language.
macro_rules! texts {
    ($($(#[$doc:meta])* $name:ident: $en:expr, $es:expr;)*) => {
        $($(#[$doc])* pub fn $name() -> &'static str {
            pick($en, $es)
        })*
    };
}

pub const APP_NAME: &str = "Gigapair";
texts! {
    contacts: "Contacts", "Contactos";
    add_contact: "Add contact", "Agregar contacto";
    history: "History", "Historial";
    settings: "Settings", "Configuración";
    no_contacts: "No contacts yet. Pair with another device to start.", "Aún no tienes contactos. Vincula otro dispositivo para empezar.";
    online: "Online", "En línea";
    offline: "Offline", "Desconectado";
    keeping_awake: "Preventing sleep", "Evitando la suspensión";
    connecting_service: "Connecting to the Gigapair service…", "Conectando con el servicio de Gigapair…";
    select_contact: "Select a contact to send files, or add one.", "Elige un contacto para enviarle archivos, o agrega uno.";
}

texts! {
    choose_files: "Choose files…", "Elegir archivos…";
    choose_folder: "Choose folder…", "Elegir carpeta…";
    auto_accept_label: "Accept its transfers automatically", "Aceptar sus transferencias automáticamente";
    rename: "Rename…", "Cambiar nombre…";
    remove: "Remove contact…", "Eliminar contacto…";
    remove_confirm: "Remove contact", "Eliminar contacto";
}

texts! {
    accept: "Accept", "Aceptar";
    accept_to: "Accept to…", "Aceptar en…";
    reject: "Reject", "Rechazar";
    pause: "Pause", "Pausar";
    resume: "Resume", "Reanudar";
    cancel: "Cancel", "Cancelar";
    retry: "Try again", "Reintentar";
    show_in_folder: "Show in folder", "Mostrar en carpeta";
    clear_history: "Clear history", "Borrar historial";
    clear_history_confirm: "Click again to clear", "Haz clic otra vez para borrar";
    history_cleared: "History cleared. Received files stay where they are.", "Historial borrado. Los archivos recibidos siguen donde están.";
    search_history: "Search by name or contact", "Buscar por nombre o contacto";
    filter_all: "All", "Todas";
    filter_sent: "Sent", "Enviadas";
    filter_received: "Received", "Recibidas";
    filter_problems: "Only problems", "Solo con problemas";
    no_matches: "No transfers match these filters.", "Ninguna transferencia coincide con estos filtros.";
    clear_filters: "Clear filters", "Quitar filtros";
    show_more: "Show older", "Mostrar anteriores";
    details: "Details", "Detalles";
    hide_details: "Hide", "Ocultar";
    loading: "Loading…", "Cargando…";
    remove_from_history: "Remove from history", "Quitar del historial";
    removed_from_history: "Removed from the history. Received files stay where they are.", "Quitada del historial. Los archivos recibidos siguen donde están.";
    on_this_device: "On this device", "En este dispositivo";
    not_on_device: "Nothing from this transfer was saved on this device.", "No se guardó nada de esta transferencia en este dispositivo.";
    not_found: "The files are no longer where Gigapair left them: they were moved, renamed or deleted.", "Los archivos ya no están donde los dejó Gigapair: se movieron, cambiaron de nombre o se eliminaron.";
    recent: "Recent", "Recientes";
    see_all: "See all in history", "Ver todo en el historial";
    saved: "Saved", "Guardado";
    settings_shortcuts: "Keyboard shortcuts", "Atajos de teclado";
    no_history: "No finished transfers yet.", "Aún no hay transferencias terminadas.";
    direct: "Direct", "Directa";
    relay_slower: "Connected through a relay; this can be slower than a direct connection.", "Conexión a través de un relay; puede ser más lenta que una directa.";
    dismiss: "Got it", "Entendido";
}

texts! {
    create_code: "Create a new code", "Crear un código nuevo";
    new_code: "New code", "Código nuevo";
    copy: "Copy", "Copiar";
    copied: "Code copied", "Código copiado";
}
pub const CODE_PLACEHOLDER: &str = "gp1-…";
texts! {
    connect: "Connect", "Conectar";
    confirm_title: "Confirm the pairing", "Confirma la vinculación";
    confirm_text: "Both devices must show the same four words. If they differ, reject: someone may have changed the code.", "Ambos dispositivos deben mostrar las mismas cuatro palabras, siempre en inglés. Si son distintas, rechaza: alguien pudo haber cambiado el código.";
    name_placeholder: "Contact name", "Nombre del contacto";
    words_match: "Words match, pair", "Coinciden, vincular";
}

texts! {
    settings_downloads: "Download folder", "Carpeta de descargas";
    change: "Change…", "Cambiar…";
    settings_device: "Device name", "Nombre del dispositivo";
    save: "Save", "Guardar";
    settings_keep_awake: "Keep the computer awake", "Evitar que el equipo se suspenda";
    settings_notifications: "Desktop notifications", "Notificaciones de escritorio";
    settings_sounds: "Sounds", "Sonidos";
    settings_start_login: "Start with the computer", "Iniciar con el equipo";
    settings_direct_only: "Direct connections only", "Solo conexiones directas";
    settings_direct_only_note: "Never sends files through a relay; waits instead", "Nunca envía archivos por un relay; en su lugar, espera";
    relay_info_title: "What is a relay, and is it private?", "¿Qué es un relay? ¿Es privado?";
}
/// Paragraphs of the relay explanation in the settings.
pub fn relay_info() -> [&'static str; 3] {
    pick(
        [
            "A server that passes your data along when two devices can't connect directly. By default, a public one run by n0.",
            "It can't open your files, which are end-to-end encrypted. It does see both IP addresses, when you send and how much.",
            "For confidential files, turn on \"Direct connections only\" or use your own relay.",
        ],
        [
            "Un servidor que retransmite tus datos cuando dos dispositivos no pueden conectarse directamente. Por defecto, uno público operado por n0.",
            "No puede abrir tus archivos, que van cifrados de extremo a extremo. Sí ve ambas direcciones IP, cuándo envías y cuánto.",
            "Para archivos confidenciales, activa \"Solo conexiones directas\" o usa tu propio relay.",
        ],
    )
}
texts! {
    settings_discovery: "Let contacts find me after network changes", "Que mis contactos me encuentren al cambiar de red";
    settings_relay: "Custom relay", "Relay propio";
    settings_limit: "Upload limit", "Límite de subida";
    settings_verify_on_disk: "Check received files again on disk", "Verificar de nuevo en el disco lo recibido";
    settings_verify_on_disk_note: "Every block and the whole file are always checked as they arrive. This also catches errors made while writing to a failing disk, but takes longer: a 100 GB file is read once more.", "Cada bloque y el archivo completo se verifican siempre al llegar. Esto también detecta errores al escribir en un disco que falla, pero tarda más: un archivo de 100 GB se lee una vez más.";
    settings_congestion_local: "Sending pace on the same network", "Ritmo de envío en la misma red";
    settings_congestion_internet: "Sending pace over the internet", "Ritmo de envío por internet";
}
pub const CONGESTION_CUBIC: &str = "Cubic";
pub const CONGESTION_BBR: &str = "BBR";
texts! {
    settings_congestion_note: "The pace (congestion control) applies to what this device sends; Gigapair detects which network each connection uses. Cubic slows down whenever packets are lost; BBR paces by the measured speed instead.", "El ritmo (control de congestión) se aplica a lo que envía este dispositivo; Gigapair detecta qué red usa cada conexión. Cubic baja la velocidad cuando se pierden paquetes; BBR se guía por la velocidad medida.";
    settings_node: "This device's ID", "ID de este dispositivo";
    check_updates: "Check for updates", "Buscar actualizaciones";
    updates_note: "Asks GitHub for the list of Gigapair releases, only when you click or if you turn on the daily check. Nothing about you or your transfers is sent, and nothing is downloaded until you choose to.", "Pide a GitHub la lista de versiones de Gigapair, solo cuando haces clic o si activas la búsqueda diaria. No se envía nada sobre ti ni tus transferencias, y no se descarga nada hasta que lo elijas.";
    settings_auto_check: "Tell me about new versions", "Avisarme de versiones nuevas";
    settings_auto_check_text: "Asks GitHub once a day. It never installs anything on its own.", "Consulta a GitHub una vez al día. Nunca instala nada por su cuenta.";
    see_update: "See update", "Ver actualización";
    up_to_date: "You have the latest version.", "Tienes la última versión.";
    open_release: "Open the release page", "Abrir la página de la versión";
    install_update: "Update now", "Actualizar ahora";
    whats_new: "What's new", "Novedades";
    install_update_note: "Gigapair closes, installs it and opens again. Windows will ask for permission. Transfers pause and continue on their own.", "Gigapair se cierra, la instala y vuelve a abrirse. Windows pedirá permiso. Las transferencias se pausan y continúan solas.";
    downloading_update: "Downloading…", "Descargando…";
}

texts! {
    manage_contact: "Manage contact", "Administrar contacto";
    auto_accept_on: "Accepts its transfers automatically", "Sus transferencias se aceptan automáticamente";
    copy_id: "Copy device ID", "Copiar ID del dispositivo";
    id_copied: "Device ID copied", "ID del dispositivo copiado";
    keep_contact: "Keep contact", "Conservar contacto";
    remove_text: "Transfers in progress with it are cancelled. To send files again, you both have to pair again.", "Se cancelan sus transferencias en curso. Para volver a enviar archivos, ambos tendrán que vincularse otra vez.";
    cancel_title: "Cancel this transfer?", "¿Cancelar esta transferencia?";
    cancel_confirm: "Cancel transfer", "Cancelar transferencia";
    keep_going: "Keep going", "No cancelar";
    send_again: "Send again", "Enviar de nuevo";
    speed_now: "Now", "Ahora";
    speed_average: "Average", "Promedio";
    speed_peak: "Peak", "Máxima";
    time_moving: "Time transferring", "Tiempo transfiriendo";
    graph_label: "Last minute", "Último minuto";
    estimating: "Starting…", "Iniciando…";
    no_data: "No data arriving", "No están llegando datos";
    checked: "Checked", "Verificado";
    size: "Size", "Tamaño";
    drop_title: "Drop files or folders to send", "Suelta aquí archivos o carpetas para enviar";
    pair_title: "Pair a device", "Vincular un dispositivo";
    pair_intro: "You do this once per device. After that, sending is a single drop.", "Se hace una sola vez por dispositivo. Después, para enviar basta con soltar los archivos.";
    pair_start: "Start here", "Empezar aquí";
    pair_start_text: "Get a code to send to the other device", "Obtén un código para el otro dispositivo";
    pair_have: "I have a code", "Tengo un código";
    pair_have_text: "The other device already gave me one", "El otro dispositivo ya me dio uno";
    pair_both: "Gigapair must be installed and open on both devices.", "Gigapair debe estar instalado y abierto en ambos dispositivos.";
    step_copy: "Copy this code", "Copia este código";
    or_scan_qr: "or scan this QR", "o escanea este QR";
    step_paste: "Paste it on the other device", "Pégalo en el otro dispositivo";
    step_paste_text: "Send it by chat or email, or as a photo of the QR. There, open Gigapair, choose Add contact and then I have a code.", "Envíalo por chat o correo, o como foto del QR. Allí, abre Gigapair, elige Agregar contacto y luego Tengo un código.";
    step_words: "Check that both show the same four words", "Comprueba que ambos muestren las mismas cuatro palabras";
    step_words_text: "They appear here as soon as the other device uses the code.", "Aparecen aquí en cuanto el otro dispositivo usa el código. Están en inglés.";
    step_paste_here: "Paste the code", "Pega el código";
    step_words_here: "They appear here when the devices connect.", "Aparecen aquí cuando los dispositivos se conectan. Están en inglés.";
    copy_code: "Copy code", "Copiar código";
    code_expired: "This code expired.", "Este código expiró.";
    tab_general: "General", "General";
    tab_network: "Network", "Red";
    tab_advanced: "Advanced", "Avanzado";
    tab_about: "About", "Acerca de";
    settings_device_text: "What your contacts see", "El que ven tus contactos";
    settings_keep_awake_text: "Only while something is transferring", "Solo mientras se transfiere algo";
    settings_notifications_text: "Requests, and finished or failed transfers", "Solicitudes y transferencias terminadas o fallidas";
    settings_sounds_text: "For the same events, while the app is open or in the tray", "Para lo mismo, mientras la app está abierta o en la bandeja";
    settings_start_login_text: "The background service starts at login, so transfers resume and contacts can reach you", "El servicio en segundo plano arranca al iniciar sesión, para reanudar transferencias y que tus contactos te encuentren";
    settings_close_to_tray_text: "When the window is closed. Quit from the tray icon.", "Al cerrar la ventana. Para salir, usa el icono de la bandeja.";
    settings_limit_text: "Leave it empty for no limit", "Déjalo vacío para no tener límite";
    no_limit: "No limit", "Sin límite";
    bad_limit: "Type the upload limit as a number of MB per second, for example 12 or 1.5. Leave it empty for no limit.", "Escribe el límite de subida como un número de MB por segundo, por ejemplo 12 o 1,5. Déjalo vacío para no tener límite.";
    settings_discovery_text: "Publishes only the address of your relay", "Solo publica la dirección de tu relay";
    settings_relay_text: "Leave it empty for the public n0 relays", "Déjalo vacío para usar los relays públicos de n0";
    settings_congestion_local_text: "Cubic suits a good local network. Try BBR if your Wi-Fi loses packets.", "Cubic va bien en una buena red local. Prueba BBR si tu Wi-Fi pierde paquetes.";
    settings_congestion_internet_text: "Cubic is the safe choice. BBR can be faster if the connection loses packets, but it sometimes gets stuck at very low speeds.", "Cubic es la opción segura. BBR puede ser más rápido si la conexión pierde paquetes, pero a veces se queda atascado en velocidades muy bajas.";
    restart_title: "Restart the service to apply your changes", "Reinicia el servicio para aplicar los cambios";
    restart_text: "Transfers pause for a few seconds and continue on their own.", "Las transferencias se pausan unos segundos y continúan solas.";
    restart_now: "Restart now", "Reiniciar ahora";
    not_direct_short: "No direct connection", "Sin conexión directa";
    not_sending: "Waiting for you", "Esperando tu respuesta";
    relay_keeps_trying: "It starts on its own if a direct connection appears.", "Empieza sola si aparece una conexión directa.";
    relay_look_again: "Try direct again", "Reintentar directa";
    relay_anyway: "Continue through the relay", "Continuar por el relay";
    relay_help: "What is a relay?", "¿Qué es un relay?";
    relay_help_hide: "Hide explanation", "Ocultar explicación";
    route_direct: "Direct (ideal)", "Directa (ideal)";
    route_relay: "Through a relay", "Por un relay";
    you: "You", "Tú";
    server: "Server on the internet", "Servidor en internet";
}
/// The short explanation of a relay, next to the question about using one.
/// Settings → Network has the long one (`relay_info`).
pub fn relay_help_text() -> [&'static str; 3] {
    pick(
        [
            "A server that passes your data along when two devices can't connect directly.",
            "Slower: it's a detour through a shared server.",
            "Private: it can't open your files. It does see both IP addresses, when you send and how much.",
        ],
        [
            "Un servidor que retransmite tus datos cuando dos dispositivos no pueden conectarse directamente.",
            "Más lento: es un desvío por un servidor compartido.",
            "Privado: no puede abrir tus archivos. Sí ve ambas direcciones IP, cuándo envías y cuánto.",
        ],
    )
}
texts! {
    settings_ask_relay: "Ask before using a relay", "Preguntar antes de usar un relay";
    settings_ask_relay_text: "Off: it sends through the relay without asking", "Desactivado: envía por el relay sin preguntar";
}
pub fn version_line(version: &str) -> String {
    format!("Gigapair {version}")
}

pub fn updated(version: &str) -> String {
    pick(
        format!("Gigapair was updated to {version}"),
        format!("Gigapair se actualizó a la versión {version}"),
    )
}

pub fn not_updated(version: &str) -> String {
    pick(
        format!(
            "Gigapair {version} wasn't installed. Try again in Settings → About, or download it from the release page."
        ),
        format!(
            "No se instaló Gigapair {version}. Vuelve a intentarlo en Configuración → Acerca de, o descárgala de la página de la versión."
        ),
    )
}

/// `Gigapair 1.2.3 (pre-release) is available.`
pub fn update_found(version: &str, prerelease: bool) -> String {
    let kind = prerelease_mark(prerelease);
    pick(
        format!("Gigapair {version}{kind} is available."),
        format!("Gigapair {version}{kind} está disponible."),
    )
}

fn prerelease_mark(prerelease: bool) -> &'static str {
    if prerelease {
        pick(" (pre-release)", " (versión preliminar)")
    } else {
        ""
    }
}

pub fn update_available(version: &str, prerelease: bool) -> String {
    let kind = prerelease_mark(prerelease);
    pick(
        format!(
            "Gigapair {version}{kind} is available. Download it and install it over this version: your contacts, settings and history are kept."
        ),
        format!(
            "Gigapair {version}{kind} está disponible. Descárgala e instálala sobre esta versión: se conservan tus contactos, la configuración y el historial."
        ),
    )
}

texts! {
    settings_logs: "Logs folder", "Carpeta de registros (logs)";
    logs_note: "Logs of the service and the app, one file per day, the last 7 days. They stay on this computer and contain no keys or pairing codes; attach them when reporting a problem.", "Registros del servicio y de la app, un archivo por día, de los últimos 7 días. No salen de este equipo ni contienen claves o códigos de vinculación; adjúntalos al informar de un problema.";
    settings_reset: "Delete this device's data", "Eliminar los datos de este dispositivo";
    reset_note: "Deletes your contacts, this device's identity, the transfer history, the settings and the logs, and Gigapair stops starting at login. Transfers in progress are cancelled. Your contacts aren't told anything: to them this device just appears offline. Received files are kept. Use it to start over, or before uninstalling to leave nothing behind; to use Gigapair again, every contact must pair again. The app closes when it's done.", "Elimina tus contactos, la identidad de este dispositivo, el historial, la configuración y los registros, y Gigapair deja de iniciarse con el equipo. Se cancelan las transferencias en curso. Tus contactos no reciben ningún aviso: solo verán este dispositivo como desconectado. Los archivos recibidos se conservan. Sirve para empezar de cero, o para no dejar nada antes de desinstalar; para volver a usar Gigapair, habrá que vincular de nuevo cada contacto. Al terminar, la app se cierra.";
    reset: "Delete data…", "Eliminar datos…";
    reset_confirm: "Click again to delete everything", "Haz clic otra vez para eliminar todo";
    resetting: "Deleting…", "Eliminando…";
}

pub fn incoming_request(name: &str, label: &str, bytes: u64) -> String {
    format!(
        "{name} {} {label} ({})",
        wants_to_send(),
        format_bytes(bytes)
    )
}

pub fn paired(name: &str) -> String {
    pick(
        format!("Paired with {name}"),
        format!("Vinculado con {name}"),
    )
}

pub fn pair_request(name: &str) -> String {
    pick(
        format!("{name} used your pairing code"),
        format!("{name} usó tu código de vinculación"),
    )
}

pub fn expires_in(secs: i64) -> String {
    let left = format!("{}:{:02}", secs / 60, secs % 60);
    pick(format!("Expires in {left}"), format!("Expira en {left}"))
}

pub fn sent_warnings(n: usize) -> String {
    pick(
        format!("{n} item(s) skipped (symlinks or unreadable); see the service log"),
        format!(
            "{n} elemento(s) omitido(s) (enlaces simbólicos o ilegibles); mira el registro del servicio"
        ),
    )
}

texts! {
    settings_close_to_tray: "Keep Gigapair in the tray", "Mantener Gigapair en la bandeja";
    tray_open: "Open Gigapair", "Abrir Gigapair";
    tray_quit: "Quit Gigapair", "Salir de Gigapair";
    tray_idle: "No active transfers", "Sin transferencias activas";
    tray_disconnected: "Connecting to the service…", "Conectando con el servicio…";
    tray_paused: "paused", "en pausa";
}

pub fn tray_transfers(n: usize, percent: u32) -> String {
    if n == 1 {
        pick(
            format!("1 transfer, {percent}%"),
            format!("1 transferencia, {percent}%"),
        )
    } else {
        pick(
            format!("{n} transfers, {percent}%"),
            format!("{n} transferencias, {percent}%"),
        )
    }
}

pub fn tray_requests(n: usize) -> String {
    if n == 1 {
        pick("1 request waiting", "1 solicitud en espera").into()
    } else {
        pick(
            format!("{n} requests waiting"),
            format!("{n} solicitudes en espera"),
        )
    }
}
texts! {
    open: "Open", "Abrir";
}

texts! {
    wants_to_send: "wants to send you", "quiere enviarte";
    history_meta: "Finished transfers with every contact, newest first", "Transferencias terminadas con todos los contactos, las más recientes primero";
    today: "Today", "Hoy";
    yesterday: "Yesterday", "Ayer";
    completed: "Completed", "Completada";
    rejected_by_you: "Rejected by you", "Rechazada por ti";
    settings_appearance: "Appearance", "Apariencia";
    language_title: "Language", "Idioma";
    language_text: "For the app and its notifications. System uses your computer's language.", "De la app y sus notificaciones. \"Sistema\" usa el idioma de tu equipo.";
    amount_sent: "Sent", "Enviado";
    amount_received: "Received", "Recibido";
    connection_lost: "the service connection was lost", "se perdió la conexión con el servicio";
    no_service_program: "gigapaird was not found next to the app", "no se encontró gigapaird junto a la app";
    data_deleted: "Gigapair's data was deleted from this device", "se eliminaron los datos de Gigapair de este dispositivo";
    cut: "Cut", "Cortar";
    paste: "Paste", "Pegar";
    select_all: "Select All", "Seleccionar todo";
    theme_system: "System", "Sistema";
    theme_light: "Light", "Claro";
    theme_dark: "Dark", "Oscuro";
}

pub fn drop_hint(name: &str) -> String {
    pick(
        format!("Anywhere on this page works. They go to {name}."),
        format!("Sirve cualquier parte de esta página. Se envían a {name}."),
    )
}

pub fn sending_to(name: &str) -> String {
    pick(format!("Sending to {name}"), format!("Enviando a {name}"))
}

pub fn receiving_from(name: &str) -> String {
    pick(
        format!("Receiving from {name}"),
        format!("Recibiendo de {name}"),
    )
}

pub fn files(n: u64) -> String {
    if n == 1 {
        pick("1 file", "1 archivo").into()
    } else {
        pick(format!("{n} files"), format!("{n} archivos"))
    }
}

pub fn sent_to(name: &str, files_count: u64) -> String {
    format!("{} {name}, {}", pick("to", "a"), files(files_count))
}

pub fn received_from(name: &str, files_count: u64) -> String {
    format!("{} {name}, {}", pick("from", "de"), files(files_count))
}

pub fn time_left(eta: &str) -> String {
    pick(format!("{eta} left"), format!("Faltan {eta}"))
}

pub fn of_total(total: &str, unit: &str) -> String {
    format!("{} {total} {unit}", pick("of", "de"))
}

pub fn via_relay(name: Option<&str>) -> String {
    let via = pick("Via relay", "Por relay");
    match name {
        Some(name) => format!("{via} {name}"),
        None => via.into(),
    }
}

pub fn failed_at(percent: f64) -> String {
    pick(
        format!("Failed at {percent}%"),
        format!("Falló al {percent}%"),
    )
}

pub fn cancelled_at(percent: f64) -> String {
    pick(
        format!("Cancelled at {percent}%"),
        format!("Cancelada al {percent}%"),
    )
}

pub fn rejected_by(name: &str) -> String {
    pick(
        format!("Rejected by {name}"),
        format!("Rechazada por {name}"),
    )
}

/// A shortcut as written on this system: `Ctrl+O`, or `⌘O` on macOS.
pub fn key(k: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("⌘{k}")
    } else {
        format!("Ctrl+{k}")
    }
}

/// `Ctrl+Shift+O`, or `⇧⌘O` on macOS.
pub fn key_shift(k: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("⇧⌘{k}")
    } else {
        format!("Ctrl+Shift+{k}")
    }
}

/// The shortcut list in the settings: keys, then what they do.
pub fn shortcuts() -> Vec<(String, &'static str)> {
    vec![
        (
            key("O"),
            pick(
                "Send files to the open contact",
                "Enviar archivos al contacto abierto",
            ),
        ),
        (
            key_shift("O"),
            pick(
                "Send a folder to the open contact",
                "Enviar una carpeta al contacto abierto",
            ),
        ),
        (
            format!("{} … {}", key("1"), key("9")),
            pick("Open a contact", "Abrir un contacto"),
        ),
        (key("N"), pick("Add a contact", "Agregar un contacto")),
        (
            key("F"),
            pick("Search the history", "Buscar en el historial"),
        ),
        (key(","), settings()),
        (
            "Enter".to_owned(),
            pick(
                "Save or confirm the field you are typing in",
                "Guardar o confirmar el campo en el que escribes",
            ),
        ),
        (
            "Esc".to_owned(),
            pick(
                "Cancel renaming, or close a question",
                "Cancelar el cambio de nombre o cerrar una pregunta",
            ),
        ),
    ]
}

pub fn no_transfers_hint(name: &str) -> String {
    let key = key("O");
    pick(
        format!("Nothing on the way to or from {name}. You can also press {key} to choose files."),
        format!(
            "No hay nada en camino hacia o desde {name}. También puedes pulsar {key} para elegir archivos."
        ),
    )
}

pub fn offline_hint(name: &str) -> String {
    pick(
        format!(
            "{name} is offline. What you send waits in the queue and starts on its own when {name} is back."
        ),
        format!(
            "{name} no está en línea. Lo que envíes espera en la cola y empieza solo cuando {name} vuelva."
        ),
    )
}

pub fn renamed(name: &str) -> String {
    pick(
        format!("Renamed to {name}"),
        format!("Ahora se llama {name}"),
    )
}

pub fn contact_removed(name: &str) -> String {
    pick(
        format!("{name} was removed from your contacts"),
        format!("Se eliminó a {name} de tus contactos"),
    )
}

pub fn file_count_title(n: u64) -> String {
    format!("{} ({n})", pick("Files", "Archivos"))
}

pub fn more_files(n: u64) -> String {
    pick(format!("… and {n} more"), format!("… y {n} más"))
}

/// When a finished transfer started and ended, and how long it took.
pub fn timing(started: &str, finished: &str, took: &str) -> String {
    pick(
        format!(
            "Started {started}, finished {finished} ({took}, including any wait for an answer)"
        ),
        format!("Inicio: {started}. Fin: {finished} ({took}, incluida la espera de una respuesta)"),
    )
}

/// Under a contact in the sidebar while data moves: `Sending, 1m 03s left`.
pub fn moving_line(direction: Direction, rest: &str) -> String {
    let doing = match direction {
        Direction::Send => pick("Sending", "Enviando"),
        Direction::Receive => pick("Receiving", "Recibiendo"),
    };
    format!("{doing}, {}", rest.to_lowercase())
}

/// What cancelling throws away.
pub fn cancel_text(direction: Direction, name: &str, done: u64) -> String {
    let done = format_bytes(done);
    match direction {
        Direction::Send => pick(
            format!("The {done} already sent will be deleted from {name}."),
            format!("Se eliminarán de {name} los {done} ya enviados."),
        ),
        Direction::Receive => pick(
            format!("The {done} already received will be deleted from this device."),
            format!("Se eliminarán de este dispositivo los {done} ya recibidos."),
        ),
    }
}

pub fn no_direct(name: &str) -> String {
    pick(
        format!("No direct connection to {name}"),
        format!("Sin conexión directa con {name}"),
    )
}

pub fn remove_title(name: &str) -> String {
    pick(format!("Remove {name}?"), format!("¿Eliminar a {name}?"))
}

pub fn average_speed(bps: u64) -> String {
    let speed = format_bytes(bps);
    pick(
        format!("{speed}/s on average"),
        format!("{speed}/s de promedio"),
    )
}

/// The scale of the speed graph.
pub fn graph_top(bps: u64) -> String {
    format!("{} {}/s", pick("Up to", "Hasta"), format_bytes(bps))
}

/// Like `format_duration`, down to tenths for very short transfers.
pub fn short_time(ms: u64) -> String {
    if ms < 10_000 {
        format!("{:.1}s", ms as f64 / 1000.)
    } else {
        format_duration(ms / 1000)
    }
}

/// An error message as a sentence: starts with a capital.
pub fn sentence(msg: &str) -> String {
    let mut chars = msg.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

pub fn status(status: TransferStatus) -> &'static str {
    let es = match status {
        TransferStatus::Preparing => "Preparando",
        TransferStatus::WaitingAccept => "Esperando que acepten",
        TransferStatus::PendingAccept => "Esperando tu respuesta",
        TransferStatus::Queued => "En cola",
        TransferStatus::Transferring => "Transfiriendo",
        TransferStatus::Paused => "En pausa",
        TransferStatus::Verifying => "Verificando",
        TransferStatus::Completed => "Completada",
        TransferStatus::Rejected => "Rechazada",
        TransferStatus::Cancelled => "Cancelada",
        TransferStatus::Failed => "Fallida",
    };
    pick(status.label(), es)
}

pub fn unexpected_reply(reply: &impl std::fmt::Debug) -> String {
    pick(
        format!("unexpected reply: {reply:?}"),
        format!("respuesta inesperada: {reply:?}"),
    )
}

fn same_network_hint(name: &str) -> String {
    format!(
        "Parece que tú y {name} comparten router. Conecten ambos equipos al mismo Wi-Fi, o por cable."
    )
}

/// The first-use explanation of a relay.
pub fn relay_notice() -> &'static str {
    pick(
        api::RELAY_NOTICE,
        "Un relay no puede abrir tus archivos, que van cifrados de extremo a extremo. Sí ve ambas direcciones IP, cuándo envías y cuánto. Para evitar los relays, activa \"Solo conexiones directas\" en la configuración.",
    )
}

/// Next to the question about using a relay.
pub fn relay_advice(name: &str, same_network: bool) -> String {
    let check = if same_network {
        same_network_hint(name)
    } else {
        "Antes de continuar, revisa en ambos dispositivos: VPN apagada, Gigapair permitido en el firewall y el mismo Wi-Fi si están juntos.".to_owned()
    };
    pick(
        api::relay_advice(name, same_network),
        format!(
            "Los archivos pasarían por un relay, un servidor intermedio. Funciona, pero suele ser mucho más lento que una conexión directa. {check}"
        ),
    )
}

/// Next to a transfer that goes through a relay.
pub fn relay_in_use(name: &str, same_network: bool) -> String {
    let mut es = format!(
        "Gigapair no pudo conectarse directamente con {name}, así que esto pasa por un relay, un servidor intermedio. Funciona, pero suele ser más lento."
    );
    if same_network {
        es = format!("{es} {}", same_network_hint(name));
    }
    pick(api::relay_in_use(name, same_network), es)
}

const MONTHS: [&str; 12] = [
    "enero",
    "febrero",
    "marzo",
    "abril",
    "mayo",
    "junio",
    "julio",
    "agosto",
    "septiembre",
    "octubre",
    "noviembre",
    "diciembre",
];

/// `10 November`, with the year if asked.
pub fn day(day: chrono::NaiveDate, year: bool) -> String {
    use chrono::Datelike;
    let month = MONTHS[day.month0() as usize];
    if year {
        pick(
            day.format("%-d %B %Y").to_string(),
            format!("{} de {month} de {}", day.day(), day.year()),
        )
    } else {
        pick(
            day.format("%-d %B").to_string(),
            format!("{} de {month}", day.day()),
        )
    }
}

/// `10 Nov 14:30`.
pub fn day_and_time(at: chrono::DateTime<chrono::Local>) -> String {
    use chrono::Datelike;
    let month = &MONTHS[at.month0() as usize][..3];
    pick(
        at.format("%-d %b %H:%M").to_string(),
        format!("{} {month} {}", at.day(), at.format("%H:%M")),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use gigapair_core::lang::{self, Lang};

    #[test]
    fn spanish() {
        lang::with(Lang::Es, || {
            assert_eq!(history(), "Historial");
            assert_eq!(
                moving_line(Direction::Send, &time_left("5s")),
                "Enviando, faltan 5s"
            );
            // The history hides a stored reason that repeats the outcome.
            assert_eq!(rejected_by("Ana"), lang::message("Rejected by Ana"));
            let date = chrono::NaiveDate::from_ymd_opt(2025, 3, 4).unwrap();
            assert_eq!(day(date, true), "4 de marzo de 2025");
            assert_eq!(day(date, false), "4 de marzo");
        });
        assert_eq!(
            moving_line(Direction::Send, &time_left("5s")),
            "Sending, 5s left"
        );
    }
}
