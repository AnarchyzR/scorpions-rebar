//! What the updater gets from the real GitHub: `cargo run --example from_github -- 1.8.0 Games`. It asks for
//! a newer version as the program does, then gets that release's file into memory, shows its SHA-256 and
//! throws it away.

use setup::update::{self, Program};

fn main() {
    println!("a newer version than {}: {:?}", update::Version::mine(), update::look(Program::Setup));
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [version, program] = &args[..] else { return println!("which file? for example: 1.8.0 Games") };
    let url = format!("https://github.com/Wallsy19/scorpions-rebar/releases/download/v{version}/Scorpions-Rebar-{version}-{program}.exe");
    let mut steps = 0;
    match update::get(&url, 64 << 20, &mut |_| steps += 1) {
        Ok(data) => {
            let sum: String = update::sha256(&data).unwrap().iter().map(|b| format!("{b:02x}")).collect();
            println!("{} bytes in {steps} pieces, SHA-256 {sum}", data.len());
        }
        Err(e) => println!("{e}"),
    }
}
