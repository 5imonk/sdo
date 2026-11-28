//! Median replace / graph-refresh / forward-kNN cost → `out/rknn_replace.csv`.
//!
//! ```bash
//! cargo run --release --bin rknn_report
//! ```

use sdo_benches::rknn::{measure_case, RknnKind, RKNN_KS, RKNN_XS};
use std::fs;
use std::path::PathBuf;

fn main() {
    let mut lines = vec![
        "kind,k,x,chi,replace_us,stale_density,stale_graph,refresh_graph_us,refresh_knn_us"
            .to_string(),
    ];
    for kind in RknnKind::all() {
        for &k in &RKNN_KS {
            for &x in &RKNN_XS {
                eprintln!("measure {} k={k} x={x}", kind.as_str());
                let row = measure_case(kind, k, x);
                println!(
                    "{}\tk={}\tx={}\treplace={:.1}µs\tgraph={:.1}µs\tknn={:.1}µs\tstale_d={}\tstale_g={}",
                    row.kind,
                    row.k,
                    row.x,
                    row.replace_us,
                    row.refresh_graph_us,
                    row.refresh_knn_us,
                    row.stale_density,
                    row.stale_graph,
                );
                lines.push(format!(
                    "{},{},{},{},{:.3},{:.1},{:.1},{:.3},{:.3}",
                    row.kind,
                    row.k,
                    row.x,
                    fmt_chi(row.chi),
                    row.replace_us,
                    row.stale_density,
                    row.stale_graph,
                    row.refresh_graph_us,
                    row.refresh_knn_us,
                ));
            }
        }
    }

    let path = PathBuf::from("out/rknn_replace.csv");
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create out/");
    }
    fs::write(&path, lines.join("\n") + "\n").expect("write csv");
    eprintln!("wrote {}", path.display());
}

fn fmt_chi(chi: f64) -> String {
    if chi == 0.0 {
        "0".to_string()
    } else {
        format!("{chi}")
    }
}
