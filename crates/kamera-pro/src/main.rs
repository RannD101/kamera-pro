//! Titik masuk biner `kamera-pro`.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args = kamera_pro::args::Args::parse(std::env::args().skip(1));
    match kamera_pro::run(&args) {
        Ok(output) => {
            println!("{output}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{}", err.message);
            ExitCode::from(err.code.clamp(1, 255) as u8)
        }
    }
}
