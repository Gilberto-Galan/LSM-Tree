use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use crate::{Entry, Key, Value};

const FOOTER_SIZE: u64 = 16;

#[derive(Debug, Clone)]
struct IndexEntry {
    key: Key,
    offset: u64,
}

pub struct SsTable;

impl SsTable {
    /// Escribe entradas ordenadas por clave de forma atómica vía archivo temporal.
    pub fn write_sorted(path: &Path, entries: &[(Key, Entry)]) -> io::Result<()> {
        let tmp_path = Self::temp_path(path);
        let file = File::create(&tmp_path)?;
        let mut writer = BufWriter::new(file);

        let mut index: Vec<IndexEntry> = Vec::new();
        let mut current_offset: u64 = 0;

        for (key, entry) in entries {
            index.push(IndexEntry {
                key: key.clone(),
                offset: current_offset,
            });
            let written = Self::write_record(&mut writer, key, entry)?;
            current_offset += written;
        }

        let index_offset = current_offset;
        let mut index_bytes_written: u64 = 0;

        for item in &index {
            let k_len = item.key.len() as u32;
            writer.write_all(&k_len.to_le_bytes())?;
            writer.write_all(&item.key)?;
            writer.write_all(&item.offset.to_le_bytes())?;
            index_bytes_written += 4 + item.key.len() as u64 + 8;
        }

        writer.write_all(&index_offset.to_le_bytes())?;
        writer.write_all(&index_bytes_written.to_le_bytes())?;
        writer.flush()?;
        writer.get_ref().sync_all()?;
        drop(writer);

        fs::rename(&tmp_path, path)?;
        Ok(())
    }

    /// Busca una clave en una SSTable.
    /// Devuelve `Ok(Some(Entry::Put(_)))` si existe, `Ok(Some(Entry::Delete))` si hay tombstone,
    /// o `Ok(None)` si la clave no está en este archivo.
    pub fn get(path: &Path, target_key: &[u8]) -> io::Result<Option<Entry>> {
        let file = File::open(path)?;
        let file_len = file.metadata()?.len();
        if file_len < FOOTER_SIZE {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "SSTable demasiado corta para contener footer",
            ));
        }

        let mut reader = BufReader::new(file);

        // 1. Leer footer desde el final
        reader.seek(SeekFrom::End(-(FOOTER_SIZE as i64)))?;
        let mut footer_buf = [0u8; 16];
        reader.read_exact(&mut footer_buf)?;

        let index_offset = u64::from_le_bytes(footer_buf[0..8].try_into().unwrap());
        let index_len = u64::from_le_bytes(footer_buf[8..16].try_into().unwrap());

        if index_offset + index_len + FOOTER_SIZE != file_len {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Offsets de índice corruptos en SSTable",
            ));
        }

        // 2. Cargar índice
        reader.seek(SeekFrom::Start(index_offset))?;
        let mut index_buf = vec![0u8; index_len as usize];
        reader.read_exact(&mut index_buf)?;
        let index = Self::parse_index(&index_buf)?;

        if index.is_empty() {
            return Ok(None);
        }

        // 3. Ubicar el último índice con `idx.key <= target_key`
        let pos = index.partition_point(|entry| entry.key.as_slice() <= target_key);
        if pos == 0 {
            return Ok(None);
        }

        let candidate_offset = index[pos - 1].offset;
        reader.seek(SeekFrom::Start(candidate_offset))?;

        // 4. Escanear desde `candidate_offset` hasta `index_offset`
        while reader.stream_position()? < index_offset {
            let (key, entry) = Self::read_record(&mut reader)?;
            match key.as_slice().cmp(target_key) {
                std::cmp::Ordering::Less => continue,
                std::cmp::Ordering::Equal => return Ok(Some(entry)),
                std::cmp::Ordering::Greater => break,
            }
        }

        Ok(None)
    }

    /// Lee todos los registros ordenados de una SSTable (útil para compactación).
    pub fn read_all(path: &Path) -> io::Result<Vec<(Key, Entry)>> {
        let file = File::open(path)?;
        let file_len = file.metadata()?.len();
        if file_len < FOOTER_SIZE {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "SSTable inválida",
            ));
        }

        let mut reader = BufReader::new(file);
        reader.seek(SeekFrom::End(-(FOOTER_SIZE as i64)))?;
        let mut footer_buf = [0u8; 16];
        reader.read_exact(&mut footer_buf)?;
        let index_offset = u64::from_le_bytes(footer_buf[0..8].try_into().unwrap());

        reader.seek(SeekFrom::Start(0))?;
        let mut out = Vec::new();
        while reader.stream_position()? < index_offset {
            out.push(Self::read_record(&mut reader)?);
        }
        Ok(out)
    }

    /// [op: 1 byte][key_len: u32 LE][val_len: u32 LE][key][val]
    fn write_record<W: Write>(writer: &mut W, key: &[u8], entry: &Entry) -> io::Result<u64> {
        let (op, val): (u8, &[u8]) = match entry {
            Entry::Put(v) => (1, v.as_slice()),
            Entry::Delete => (2, &[]),
        };
        writer.write_all(&[op])?;
        writer.write_all(&(key.len() as u32).to_le_bytes())?;
        writer.write_all(&(val.len() as u32).to_le_bytes())?;
        writer.write_all(key)?;
        writer.write_all(val)?;
        Ok(1 + 4 + 4 + key.len() as u64 + val.len() as u64)
    }

    fn read_record<R: Read>(reader: &mut R) -> io::Result<(Key, Entry)> {
        let mut op_buf = [0u8; 1];
        reader.read_exact(&mut op_buf)?;

        let mut len_buf = [0u8; 4];
        reader.read_exact(&mut len_buf)?;
        let key_len = u32::from_le_bytes(len_buf) as usize;

        reader.read_exact(&mut len_buf)?;
        let val_len = u32::from_le_bytes(len_buf) as usize;

        let mut key = vec![0u8; key_len];
        reader.read_exact(&mut key)?;

        let mut val: Value = vec![0u8; val_len];
        reader.read_exact(&mut val)?;

        let entry = match op_buf[0] {
            1 => Entry::Put(val),
            2 => Entry::Delete,
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "operación inválida en SSTable",
                ))
            }
        };

        Ok((key, entry))
    }

    fn parse_index(buf: &[u8]) -> io::Result<Vec<IndexEntry>> {
        let mut cursor = io::Cursor::new(buf);
        let mut index = Vec::new();

        while (cursor.position() as usize) < buf.len() {
            let mut k_len_buf = [0u8; 4];
            cursor.read_exact(&mut k_len_buf)?;
            let k_len = u32::from_le_bytes(k_len_buf) as usize;

            let mut key = vec![0u8; k_len];
            cursor.read_exact(&mut key)?;

            let mut off_buf = [0u8; 8];
            cursor.read_exact(&mut off_buf)?;
            let offset = u64::from_le_bytes(off_buf);

            index.push(IndexEntry { key, offset });
        }

        Ok(index)
    }

    fn temp_path(path: &Path) -> PathBuf {
        let mut os = path.as_os_str().to_os_string();
        os.push(".tmp");
        PathBuf::from(os)
    }
}