mod source;
fn main() {
    if let Some(arg) = std::env::args().nth(1) {
        if let Err(error) = source::parse(&arg) {
            eprintln!("{error}");
            std::process::exit(1);
        }
    }
}
