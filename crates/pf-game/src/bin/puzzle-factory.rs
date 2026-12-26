#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

fn main() {
    let options = main::options::Options::from_args(std::env::args_os().skip(1));
    if let Err(error) = options.and_then(main::app::run) {
        main::app::fatal(&error);
        std::process::exit(1);
    }
}
