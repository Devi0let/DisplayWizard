//! Console front end: same profiles, same config file, output you can pipe.

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args = if args.is_empty() {
        vec!["help".to_string()]
    } else {
        args
    };
    displaywizard::cli::run(&args)
}
