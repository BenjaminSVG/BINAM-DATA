use pbi_formats::Pbix;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let p = Pbix::open(std::fs::File::open(&a[1]).unwrap()).unwrap();
    p.write(std::fs::File::create(&a[2]).unwrap(), &[]).unwrap();
}
