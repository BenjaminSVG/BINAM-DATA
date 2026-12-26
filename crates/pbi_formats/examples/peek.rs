use pbi_formats::datamodel::{abf::Abf, read_tables, Value};
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let abf = std::fs::read(&a[0]).unwrap();
    let t = read_tables(&Abf::parse(&abf).unwrap()).unwrap();
    for tb in t.iter().filter(|t| t.name == a[1]) {
        for c in &tb.columns {
            if c.name == a[2] {
                println!("{:?}", &c.values[..c.values.len().min(5)]);
                let m = c.values.iter().filter_map(|v| if let Value::Currency(i) = v { Some(*i) } else { None }).min();
                println!("min currency {:?}", m);
            }
        }
    }
}
