//! D4 con un subconjunto de tablas (biseccion). Uso: d4sub src.pbix orig.abf salida.pbix i,j,k   (indices de tabla)
use pbi_formats::datamodel::{abf::Abf, model_write, read_tables, xpress9};
use pbi_formats::Pbix;
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let pbix = Pbix::open(std::fs::File::open(&a[0]).unwrap()).unwrap();
    let abf = std::fs::read(&a[1]).unwrap();
    let all = read_tables(&Abf::parse(&abf).unwrap()).unwrap();
    let idx: Vec<usize> = a[3].split(',').map(|x| x.parse().unwrap()).collect();
    for (i, t) in all.iter().enumerate() {
        println!("{i} {} cols={} rows={}", t.name, t.columns.len(), t.rows());
    }
    let drop_types: Vec<u32> = std::env::var("DROP_TYPES").unwrap_or_default().split(',').filter_map(|x| x.parse().ok()).collect();
    let drop_names: Vec<String> = std::env::var("DROP_NAMES").unwrap_or_default().split(',').map(String::from).collect();
    let mut tabs: Vec<_> = all.into_iter().enumerate().filter(|(i, _)| idx.contains(i)).map(|(_, t)| t).collect();
    for t in tabs.iter_mut() {
        t.columns.retain(|c| !drop_types.contains(&c.data_type) && !drop_names.contains(&c.name));
    }
    let dm = model_write::write_datamodel(&tabs, &Default::default()).unwrap();
    let _ = xpress9::detect(&dm);
    pbix.write(std::fs::File::create(&a[2]).unwrap(), &[("DataModel", dm)]).unwrap();
}
