//! Text of the notifications, in English and Spanish.

use gigapair_core::api::RELAY_NOTICE;
use gigapair_core::lang::{label, pick};
use gigapair_core::types::{Direction, TransferInfo, format_bytes};

/// `buttons`: the notification has Accept and Decline.
pub fn incoming(t: &TransferInfo, buttons: bool) -> String {
    let (name, label, size) = (&t.peer_name, label(&t.label), format_bytes(t.total_bytes));
    let what = pick(
        format!("{name} wants to send you {label} ({size})."),
        format!("{name} quiere enviarte {label} ({size})."),
    );
    if buttons {
        return what;
    }
    let how = pick("Open Gigapair to accept.", "Abre Gigapair para aceptar.");
    format!("{what} {how}")
}

pub fn update_available(version: &str) -> String {
    pick(
        format!("Gigapair {version} is available"),
        format!("Gigapair {version} está disponible"),
    )
}

pub fn update_available_text() -> &'static str {
    pick(
        "Open Gigapair to update, in Settings → About.",
        "Abre Gigapair para actualizar, en Configuración → Acerca de.",
    )
}

pub fn pairing(name: &str, words: &str) -> String {
    pick(
        format!("{name} used your pairing code. Check that both devices show: {words}"),
        format!(
            "{name} usó tu código de vinculación. Comprueba que ambos dispositivos muestren: {words}"
        ),
    )
}

pub fn relay_notice() -> &'static str {
    pick(
        RELAY_NOTICE,
        "Un relay no puede abrir tus archivos, que van cifrados de extremo a extremo. Sí ve ambas direcciones IP, cuándo envías y cuánto. Para evitar los relays, activa \"Solo conexiones directas\" en la configuración.",
    )
}

pub fn no_direct(name: &str) -> String {
    pick(
        format!("No direct connection to {name}"),
        format!("Sin conexión directa con {name}"),
    )
}

pub fn relay_question(label: &str) -> String {
    pick(
        format!(
            "{label} is waiting. Open Gigapair to check the connection or send it through a relay anyway."
        ),
        format!(
            "{label} está en espera. Abre Gigapair para revisar la conexión o enviarlo por un relay de todas formas."
        ),
    )
}

pub fn completed(direction: Direction, label: &str) -> String {
    match direction {
        Direction::Send => pick(format!("Sent {label}"), format!("Enviado: {label}")),
        Direction::Receive => pick(format!("Received {label}"), format!("Recibido: {label}")),
    }
}

pub fn failed(label: &str) -> String {
    pick(
        format!("Transfer failed: {label}"),
        format!("Falló la transferencia: {label}"),
    )
}

pub fn declined(name: &str, label: &str) -> String {
    pick(
        format!("{name} declined {label}"),
        format!("{name} rechazó {label}"),
    )
}
