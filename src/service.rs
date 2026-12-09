use librustdesk::*;

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    let args: Vec<String> = std::env::args().collect();
    crate::common::load_custom_client();
    // Ecletica: o app aberto guarda em cache a resposta da Gravacao de Tela (ate reabrir).
    // Este processo e novo, entao responde o estado atual dos Ajustes. Sem janela, sem Dock.
    if args.len() > 1 && args[1] == "--check-screen-recording" {
        let ok = librustdesk::platform::macos::is_can_screen_recording(false);
        println!("{}", if ok { "1" } else { "0" });
        std::process::exit(0);
    }
    if args.len() > 1 && args[1] == "--write-plists" {
        if let Err(e) = librustdesk::platform::write_plists() {
            eprintln!("Failed to write plists: {}", e);
            std::process::exit(1);
        }
        std::process::exit(0);
    }
    hbb_common::init_log(false, "service");
    crate::start_os_service();
}
