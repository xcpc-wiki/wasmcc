use std::io::{self, BufReader, BufWriter};
use std::process::ExitCode;
use wasm_cc::lsp::{Exit, stdio};

fn main() -> ExitCode {
    let stdin = io::stdin();
    let stdout = io::stdout();
    match stdio::serve(
        &mut BufReader::new(stdin.lock()),
        &mut BufWriter::new(stdout.lock()),
    ) {
        Ok(Exit::Success) => ExitCode::SUCCESS,
        Ok(Exit::Failure) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("wasm-cc-lsp: {error}");
            ExitCode::FAILURE
        }
    }
}
