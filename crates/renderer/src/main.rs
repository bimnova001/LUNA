use std::process::ExitCode;

fn main() -> ExitCode {
    bim_win::dpi::set_per_monitor_dpi();
    bim_renderer::suppress_windows_error_dialogs();
    bim_renderer::logger::install_panic_hook();
    bim_renderer::logger::init();

    let args = match bim_renderer::cli::parse(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(message) => {
            eprintln!("{message}");
            bim_renderer::logger::log("error", &message);
            return ExitCode::from(bim_renderer::app::EXIT_FATAL as u8);
        }
    };

    ExitCode::from(bim_renderer::app::run(args) as u8)
}
