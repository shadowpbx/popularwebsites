use std::{collections::BTreeMap, fs};
fn main() {
    for (name, start) in [
        ("warm.csv", 3),
        ("whole-list.csv", 4),
        ("interactive.csv", 5),
    ] {
        let s = fs::read_to_string(name).unwrap();
        let mut groups = BTreeMap::new();
        for row in s.lines().skip(1) {
            let x: Vec<_> = row.split(',').collect();
            let query = if start == 5 { x[3] } else { "" };
            let role = if x[1].starts_with("release") {
                "released"
            } else if x[2] == "s7.idx" {
                "seven"
            } else {
                "original-index"
            };
            let data = groups
                .entry((query, role))
                .or_insert_with(|| vec![Vec::new(); x.len() - start]);
            for (i, num) in x[start..].iter().enumerate() {
                data[i].push(num.parse::<f64>().unwrap());
            }
        }
        println!("{name}");
        for ((q, id), mut metrics) in groups {
            print!("{q:28}  {id:14} ");
            for v in &mut metrics {
                v.sort_by(f64::total_cmp);
                print!("{} [{} .. {}]    ", v[v.len() / 2], v[0], v.last().unwrap());
            }
            println!();
        }
    }
}
