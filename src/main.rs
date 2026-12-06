use std::env;
use std::path::PathBuf;
use std::process;

use lsm_tree::{Config, LsmEngine};

fn main() {
    if let Err(err) = run() {
        eprintln!("Error: {err}");
        process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let mut args = env::args().skip(1).collect::<Vec<String>>();

    if args.is_empty() {
        print_usage();
        return Err("falta un subcomando".to_string());
    }

    let mut data_dir = PathBuf::from("./lsm_data");
    let mut memtable_max_bytes: usize = 4096;

    // Parseo opcional de flags globales antes o después del subcomando
    let mut filtered = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--dir" => {
                i += 1;
                let val = args
                    .get(i)
                    .ok_or_else(|| "--dir requiere una ruta".to_string())?;
                data_dir = PathBuf::from(val);
            }
            "--memtable-max" => {
                i += 1;
                let val = args
                    .get(i)
                    .ok_or_else(|| "--memtable-max requiere un número en bytes".to_string())?;
                memtable_max_bytes = val
                    .parse::<usize>()
                    .map_err(|_| "valor inválido para --memtable-max".to_string())?;
            }
            "-h" | "--help" | "help" => {
                print_usage();
                return Ok(());
            }
            _ => filtered.push(args[i].clone()),
        }
        i += 1;
    }

    args = filtered;
    let command = args
        .first()
        .ok_or_else(|| "falta un subcomando".to_string())?
        .as_str();

    let config = Config {
        data_dir,
        memtable_max_bytes,
    };

    let mut engine = LsmEngine::open(config).map_err(|e| format!("no se pudo abrir el motor: {e}"))?;

    match command {
        "put" => {
            if args.len() != 3 {
                return Err("uso: put <clave> <valor>".to_string());
            }
            let key = args[1].as_bytes().to_vec();
            let value = args[2].as_bytes().to_vec();
            engine
                .put(key, value)
                .map_err(|e| format!("fallo en put: {e}"))?;
            println!("OK");
        }
        "get" => {
            if args.len() != 2 {
                return Err("uso: get <clave>".to_string());
            }
            let key = args[1].as_bytes();
            match engine.get(key).map_err(|e| format!("fallo en get: {e}"))? {
                Some(val) => println!("{}", String::from_utf8_lossy(&val)),
                None => {
                    println!("(no encontrado)");
                    process::exit(1);
                }
            }
        }
        "delete" => {
            if args.len() != 2 {
                return Err("uso: delete <clave>".to_string());
            }
            let key = args[1].as_bytes().to_vec();
            engine
                .delete(key)
                .map_err(|e| format!("fallo en delete: {e}"))?;
            println!("DELETED");
        }
        "compact" => {
            if args.len() != 1 {
                return Err("uso: compact".to_string());
            }
            engine
                .compact()
                .map_err(|e| format!("fallo en compact: {e}"))?;
            println!("COMPACTED (SSTables actuales: {})", engine.sst_paths.len());
        }
        other => {
            print_usage();
            return Err(format!("subcomando desconocido: {other}"));
        }
    }

    Ok(())
}

fn print_usage() {
    eprintln!(
        "\
Uso:
  lsm-tree [--dir <ruta>] [--memtable-max <bytes>] <subcomando> [argumentos]

Subcomandos:
  put <clave> <valor>   Inserta o actualiza una clave
  get <clave>           Consulta el valor de una clave
  delete <clave>        Marca una clave como eliminada (tombstone)
  compact               Fusiona SSTables y limpia tombstones
  help                  Muestra esta ayuda"
    );
}