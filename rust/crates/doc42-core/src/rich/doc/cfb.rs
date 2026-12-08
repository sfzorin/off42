//! Minimal reader for OLE compound files ([MS-CFB]) that holds the streams of a Word 97 document.
//! Every chain walk is bounded by the number of sectors in the file, so cycles and huge counts fail cleanly.
use super::super::Error;

const SIGNATURE: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
const END_OF_CHAIN: u32 = 0xFFFF_FFFE;
const FREE: u32 = 0xFFFF_FFFF;
const MAX_REGULAR: u32 = 0xFFFF_FFFA;
const NO_STREAM: u32 = 0xFFFF_FFFF;

fn bad(what: &str) -> Error {
    Error::Invalid(format!("compound file: {what}"))
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at.checked_add(2)?)?.try_into().ok()?))
}
fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

struct Entry {
    name: String,
    kind: u8,
    left: u32,
    right: u32,
    child: u32,
    start: u32,
    size: u64,
}

pub(super) struct Compound<'a> {
    bytes: &'a [u8],
    shift: u32,
    fat: Vec<u32>,
    minifat: Vec<u32>,
    mini_stream: Vec<u8>,
    entries: Vec<Entry>,
    cutoff: u64,
}

pub(super) fn is_compound(bytes: &[u8]) -> bool {
    bytes.starts_with(&SIGNATURE)
}

impl<'a> Compound<'a> {
    pub(super) fn open(bytes: &'a [u8]) -> Result<Self, Error> {
        if bytes.len() < 512 || !is_compound(bytes) {
            return Err(bad("not an OLE compound file"));
        }
        let shift = u32::from(u16_at(bytes, 30).ok_or_else(|| bad("header"))?);
        let mini_shift = u16_at(bytes, 32).ok_or_else(|| bad("header"))?;
        if !(shift == 9 || shift == 12) || mini_shift != 6 {
            return Err(bad("sector size"));
        }
        let size = 1usize << shift;
        let sector_count = (bytes.len().saturating_sub(size)) / size + usize::from(!bytes.len().is_multiple_of(size));
        let header = |at| u32_at(bytes, at).ok_or_else(|| bad("header"));
        let fat_sectors = header(44)? as usize;
        let dir_start = header(48)?;
        let cutoff = u64::from(header(56)?);
        let minifat_start = header(60)?;
        let mut difat_next = header(68)?;
        let difat_count = header(72)? as usize;
        if fat_sectors > sector_count || difat_count > sector_count {
            return Err(bad("sector counts"));
        }
        let mut compound = Self {
            bytes,
            shift,
            fat: Vec::new(),
            minifat: Vec::new(),
            mini_stream: Vec::new(),
            entries: Vec::new(),
            cutoff,
        };
        // DIFAT: 109 entries in the header, then chained DIFAT sectors.
        let mut fat_ids: Vec<u32> = (0..109)
            .filter_map(|i| u32_at(bytes, 76 + i * 4))
            .filter(|id| *id <= MAX_REGULAR)
            .collect();
        let per_sector = size / 4 - 1;
        let mut seen = 0usize;
        while difat_next <= MAX_REGULAR && fat_ids.len() < fat_sectors {
            seen += 1;
            if seen > sector_count {
                return Err(bad("DIFAT chain"));
            }
            let sector = compound.sector(difat_next)?;
            fat_ids.extend(
                (0..per_sector)
                    .filter_map(|i| u32_at(sector, i * 4))
                    .filter(|id| *id <= MAX_REGULAR),
            );
            difat_next = u32_at(sector, per_sector * 4).ok_or_else(|| bad("DIFAT"))?;
        }
        fat_ids.truncate(fat_sectors.max(1).min(fat_ids.len()));
        if fat_ids.is_empty() {
            return Err(bad("no FAT"));
        }
        let mut fat = Vec::with_capacity(fat_ids.len() * (size / 4));
        for id in fat_ids {
            let sector = compound.sector(id)?;
            fat.extend((0..size / 4).filter_map(|i| u32_at(sector, i * 4)));
        }
        // Entries beyond the file's sectors can only point outside it.
        fat.truncate(sector_count.max(1));
        compound.fat = fat;
        let directory = compound.chain_bytes(dir_start, None)?;
        for raw in directory.as_chunks::<128>().0 {
            let name_len = (u16_at(raw, 64).unwrap_or(0) as usize).min(64);
            let units: Vec<u16> = (0..name_len / 2)
                .filter_map(|i| u16_at(raw, i * 2))
                .take_while(|u| *u != 0)
                .collect();
            let size = if shift == 9 {
                u64::from(u32_at(raw, 120).unwrap_or(0))
            } else {
                u64::from(u32_at(raw, 120).unwrap_or(0)) | (u64::from(u32_at(raw, 124).unwrap_or(0)) << 32)
            };
            compound.entries.push(Entry {
                name: String::from_utf16_lossy(&units),
                kind: raw[66],
                left: u32_at(raw, 68).unwrap_or(NO_STREAM),
                right: u32_at(raw, 72).unwrap_or(NO_STREAM),
                child: u32_at(raw, 76).unwrap_or(NO_STREAM),
                start: u32_at(raw, 116).unwrap_or(END_OF_CHAIN),
                size,
            });
        }
        let root = compound.entries.first().ok_or_else(|| bad("no root entry"))?;
        if root.kind != 5 {
            return Err(bad("root entry"));
        }
        let (root_start, root_size) = (root.start, root.size);
        if root_size > 0 && root_start <= MAX_REGULAR {
            compound.mini_stream = compound.chain_bytes(root_start, Some(root_size))?;
            let minifat = compound.chain_bytes(minifat_start, None)?;
            compound.minifat = minifat.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect();
        }
        Ok(compound)
    }

    fn sector(&self, id: u32) -> Result<&'a [u8], Error> {
        let size = 1usize << self.shift;
        let start = (id as usize)
            .checked_add(1)
            .and_then(|n| n.checked_mul(size))
            .ok_or_else(|| bad("sector"))?;
        if start >= self.bytes.len() {
            return Err(bad("sector beyond end of file"));
        }
        // A file may end in a partial last sector.
        Ok(&self.bytes[start..(start + size).min(self.bytes.len())])
    }

    /// Bytes of a regular chain, cut to `size` when given; the walk visits each sector at most once.
    fn chain_bytes(&self, start: u32, size: Option<u64>) -> Result<Vec<u8>, Error> {
        let sector_size = 1u64 << self.shift;
        let limit = size.unwrap_or(u64::MAX);
        if limit != u64::MAX && limit > self.bytes.len() as u64 {
            return Err(bad("stream larger than file"));
        }
        let mut out = Vec::new();
        let mut id = start;
        let mut steps = 0usize;
        while id != END_OF_CHAIN && (out.len() as u64) < limit {
            if id > MAX_REGULAR || id == FREE {
                return Err(bad("sector chain"));
            }
            steps += 1;
            if steps > self.fat.len() {
                return Err(bad("sector chain cycle"));
            }
            out.extend_from_slice(self.sector(id)?);
            id = *self.fat.get(id as usize).ok_or_else(|| bad("FAT index"))?;
        }
        if let Some(size) = size {
            if (out.len() as u64) < size {
                return Err(bad("short stream"));
            }
            out.truncate(size as usize);
        } else if !(out.len() as u64).is_multiple_of(sector_size) {
            out.truncate(out.len() / sector_size as usize * sector_size as usize);
        }
        Ok(out)
    }

    fn mini_chain(&self, start: u32, size: u64) -> Result<Vec<u8>, Error> {
        let mut out = Vec::new();
        let mut id = start;
        let mut steps = 0usize;
        while (out.len() as u64) < size {
            if id > MAX_REGULAR {
                return Err(bad("mini sector chain"));
            }
            steps += 1;
            if steps > self.minifat.len() {
                return Err(bad("mini sector chain cycle"));
            }
            let at = (id as usize).checked_mul(64).ok_or_else(|| bad("mini sector"))?;
            let chunk = self
                .mini_stream
                .get(at..at + 64)
                .or_else(|| self.mini_stream.get(at..))
                .filter(|c| !c.is_empty())
                .ok_or_else(|| bad("mini sector beyond mini stream"))?;
            out.extend_from_slice(chunk);
            id = *self.minifat.get(id as usize).ok_or_else(|| bad("MiniFAT index"))?;
        }
        out.truncate(size as usize);
        Ok(out)
    }

    /// The entry named `name` (case-insensitive as in CFB) of kind `kind` among the children of `storage`.
    fn find(&self, storage: usize, name: &str, kind: u8) -> Result<Option<usize>, Error> {
        let mut stack = vec![self.entries[storage].child];
        let mut visited = vec![false; self.entries.len()];
        while let Some(index) = stack.pop() {
            if index == NO_STREAM {
                continue;
            }
            let Some(entry) = self.entries.get(index as usize) else {
                return Err(bad("directory index"));
            };
            if std::mem::replace(&mut visited[index as usize], true) {
                return Err(bad("directory cycle"));
            }
            stack.push(entry.left);
            stack.push(entry.right);
            if entry.kind == kind && entry.name.eq_ignore_ascii_case(name) {
                return Ok(Some(index as usize));
            }
        }
        Ok(None)
    }

    /// The names of the storages directly below the storage at `path` (the root when empty), at most `limit`.
    pub(super) fn storages(&self, path: &[&str], limit: usize) -> Result<Vec<String>, Error> {
        let mut at = 0;
        for storage in path {
            match self.find(at, storage, 1)? {
                Some(index) => at = index,
                None => return Ok(Vec::new()),
            }
        }
        let mut names = Vec::new();
        let mut stack = vec![self.entries[at].child];
        let mut visited = vec![false; self.entries.len()];
        while let Some(index) = stack.pop() {
            let Some(entry) = self.entries.get(index as usize) else { continue };
            if std::mem::replace(&mut visited[index as usize], true) {
                return Err(bad("directory cycle"));
            }
            stack.push(entry.left);
            stack.push(entry.right);
            if entry.kind == 1 && names.len() < limit {
                names.push(entry.name.clone());
            }
        }
        Ok(names)
    }

    /// A stream directly below the root storage, by name.
    pub(super) fn stream(&self, name: &str) -> Result<Option<Vec<u8>>, Error> {
        self.stream_at(&[name])
    }

    /// A stream by its path of storage names below the root (ObjectPool/_1234/\u{3}META).
    pub(super) fn stream_at(&self, path: &[&str]) -> Result<Option<Vec<u8>>, Error> {
        let Some((name, storages)) = path.split_last() else { return Ok(None) };
        let mut at = 0;
        for storage in storages {
            match self.find(at, storage, 1)? {
                Some(index) => at = index,
                None => return Ok(None),
            }
        }
        let Some(index) = self.find(at, name, 2)? else { return Ok(None) };
        let entry = &self.entries[index];
        if entry.size > self.bytes.len() as u64 {
            return Err(bad("stream larger than file"));
        }
        let data = if entry.size < self.cutoff {
            self.mini_chain(entry.start, entry.size)?
        } else {
            self.chain_bytes(entry.start, Some(entry.size))?
        };
        Ok(Some(data))
    }
}
