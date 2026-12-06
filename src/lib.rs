use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

pub mod engine;
pub mod sstable;

pub use engine::LsmEngine;
pub use sstable::SsTable;

pub type Key = Vec<u8>;
pub type Value = Vec<u8>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    Put(Value),
    Delete, // Tombstone
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub key: Key,
    pub entry: Entry,
}

pub struct Config {
    pub data_dir: PathBuf,
    pub memtable_max_bytes: usize,
}

pub struct MemTable {
    entries: BTreeMap<Key, Entry>,
    approx_bytes: usize,
}

impl Default for MemTable {
    fn default() -> Self {
        Self::new()
    }
}

impl MemTable {
    pub fn new() -> Self {
        Self {
            entries: BTreeMap::new(),
            approx_bytes: 0,
        }
    }

    pub fn insert(&mut self, key: Key, entry: Entry) {
        let entry_size = match &entry {
            Entry::Put(v) => v.len(),
            Entry::Delete => 0,
        };
        self.approx_bytes += key.len() + entry_size + 16;
        self.entries.insert(key, entry);
    }

    pub fn get(&self, key: &[u8]) -> Option<&Entry> {
        self.entries.get(key)
    }

    pub fn should_flush(&self, max_bytes: usize) -> bool {
        self.approx_bytes >= max_bytes
    }

    pub fn drain_sorted(&mut self) -> Vec<(Key, Entry)> {
        self.approx_bytes = 0;
        let map = std::mem::take(&mut self.entries);
        map.into_iter().collect()
    }
}

pub struct Wal {
    writer: BufWriter<File>,
    path: PathBuf,
}

impl Wal {
    pub fn open(path: impl AsRef<Path>) -> io::Result<Self> {
        let path = path.as_ref().to_path_buf();
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        Ok(Self {
            writer: BufWriter::new(file),
            path,
        })
    }

    /// Formato por registro:
    /// [op: 1 byte (1=Put, 2=Delete)][key_len: u32 LE][val_len: u32 LE][key][val]
    pub fn append(&mut self, key: &[u8], entry: &Entry) -> io::Result<()> {
        let (op, val): (u8, &[u8]) = match entry {
            Entry::Put(v) => (1, v.as_slice()),
            Entry::Delete => (2, &[]),
        };
        self.writer.write_all(&[op])?;
        self.writer.write_all(&(key.len() as u32).to_le_bytes())?;
        self.writer.write_all(&(val.len() as u32).to_le_bytes())?;
        self.writer.write_all(key)?;
        self.writer.write_all(val)?;
        self.writer.flush()
    }

    pub fn replay(path: impl AsRef<Path>) -> io::Result<Vec<Record>> {
        let file = match File::open(path) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };
        let mut reader = BufReader::new(file);
        let mut records = Vec::new();

        loop {
            let mut op_buf = [0u8; 1];
            match reader.read_exact(&mut op_buf) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => break,
                Err(e) => return Err(e),
            }

            let mut len_buf = [0u8; 4];
            reader.read_exact(&mut len_buf)?;
            let key_len = u32::from_le_bytes(len_buf) as usize;

            reader.read_exact(&mut len_buf)?;
            let val_len = u32::from_le_bytes(len_buf) as usize;

            let mut key = vec![0u8; key_len];
            reader.read_exact(&mut key)?;

            let mut val = vec![0u8; val_len];
            reader.read_exact(&mut val)?;

            let entry = match op_buf[0] {
                1 => Entry::Put(val),
                2 => Entry::Delete,
                _ => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "operación WAL inválida",
                    ))
                }
            };

            records.push(Record { key, entry });
        }

        Ok(records)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}