//! `yamaar-plugin-scan` - see `yamaar_plugin_sandbox::cli`.
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = yamaar_plugin_sandbox::cli::run(args, &mut std::io::stdout());
    std::process::exit(code);
}
