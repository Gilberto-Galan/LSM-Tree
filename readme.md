# lsm-tree

Motor de almacenamiento clave-valor embebido escrito en Rust. Implementa una
estructura **LSM-Tree** para registrar escrituras secuencialmente y mantener
los datos en archivos ordenados en disco. No requiere dependencias externas:
solo utiliza la biblioteca estándar de Rust.

## Características

- Operaciones `put`, `get` y `delete` sobre claves y valores de bytes.
- MemTable ordenada en memoria y descarga automática a archivos SSTable al
  alcanzar el límite configurado.
- Write-Ahead Log (WAL) para recuperar escrituras pendientes al volver a abrir
  el motor.
- Lectura desde SSTables y compactación para consolidar versiones y eliminar
  tombstones.
- También se puede utilizar como biblioteca Rust.

## Requisitos

- Rust y Cargo (instalables desde [rustup.rs](https://rustup.rs/)).

## Compilar y ejecutar

Desde la raíz del proyecto:

```sh
cargo build
cargo run -- --help
```

Los comandos de ejemplo usan `./datos` como directorio persistente. El
directorio se crea automáticamente si no existe:

```sh
# Guardar una clave y consultar su valor
cargo run -- --dir ./datos put usuario:1 alice
cargo run -- --dir ./datos get usuario:1

# Actualizar una clave
cargo run -- --dir ./datos put usuario:1 alicia
cargo run -- --dir ./datos get usuario:1

# Eliminar una clave y compactar los archivos SSTable
cargo run -- --dir ./datos delete usuario:1
cargo run -- --dir ./datos compact
```

Las operaciones usan el mismo directorio para conservar los datos entre
ejecuciones. Si no se especifica `--dir`, se utiliza `./lsm_data`.

### Opciones

```text
--dir <ruta>                 Directorio donde se almacenan WAL y SSTables
--memtable-max <bytes>       Umbral aproximado para descargar la MemTable
```

Ambas opciones pueden aparecer antes o después del subcomando. Por ejemplo,
este comando usa un umbral pequeño para provocar descargas frecuentes:

```sh
cargo run -- put clave valor --dir ./datos-prueba --memtable-max 128
```

El umbral predeterminado es `4096` bytes. Es una estimación del tamaño de la
MemTable, no un límite exacto de memoria.

Los subcomandos disponibles son:

| Comando | Descripción |
| --- | --- |
| `put <clave> <valor>` | Inserta o actualiza una clave. |
| `get <clave>` | Muestra el valor; si no existe, muestra `(no encontrado)` y termina con código de salida `1`. |
| `delete <clave>` | Registra la eliminación de una clave. |
| `compact` | Fusiona SSTables cuando hay al menos dos y elimina tombstones. |
| `help` o `--help` | Muestra la ayuda. |

Cada clave y valor se proporciona como un argumento de terminal. Para valores
con espacios, utiliza las comillas del shell, por ejemplo:

```sh
cargo run -- --dir ./datos put saludo "hola mundo"
cargo run -- --dir ./datos get saludo
```

## Archivos de datos

El directorio elegido contiene:

- `current.wal`: operaciones recientes que permiten reconstruir la MemTable
  al reabrir el motor.
- `sst_000001.sst`, etc.: archivos inmutables con registros ordenados e
  índice para las búsquedas.

## Usar como biblioteca

El crate expone `Config` y `LsmEngine`:

```rust
use std::path::PathBuf;
use lsm_tree::{Config, LsmEngine};

fn main() -> std::io::Result<()> {
    let config = Config {
        data_dir: PathBuf::from("./datos"),
        memtable_max_bytes: 4096,
    };
    let mut db = LsmEngine::open(config)?;

    db.put(b"color".to_vec(), b"azul".to_vec())?;
    assert_eq!(db.get(b"color")?, Some(b"azul".to_vec()));

    db.delete(b"color".to_vec())?;
    assert_eq!(db.get(b"color")?, None);
    Ok(())
}
```

## Pruebas

Para compilar y ejecutar las pruebas que Cargo detecta automáticamente:

```sh
cargo test
```

Nota: el test de integración existente está bajo `test/` (singular), una ruta
que Cargo no autodetecta. Por ello, `cargo test` actualmente termina sin
ejecutar ese test.
