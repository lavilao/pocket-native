//! ROM container parsing, NCSD cartridge images, CIA archives, NCCH
//! partitions, ExeFS, RomFS and the BLZ compression the CTR SDK applies to
//! .code.

pub mod cia;
pub mod exefs;
pub mod extras;
pub mod lz77;
pub mod ncch;
pub mod ncsd;
pub mod overlay;
mod reader;
pub mod romfs;
pub mod romfs_build;

use std::path::{Path, PathBuf};
use std::sync::Arc;

pub use cia::{version_name, Cia, Content, TitleKind};
pub use exefs::ExeFs;
pub use ncch::{n3ds_application_memory, CodeSetInfo, ExHeader, MemoryType, NcchHeader, SystemMode};
pub use ncsd::Ncsd;
pub use romfs::RomFs;

#[derive(Debug, thiserror::Error)]
pub enum FsError {
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),

    #[error("bad magic at 0x{offset:X}: expected {expected:?}, got {got:?}")]
    BadMagic {
        expected: [u8; 4],
        got: [u8; 4],
        offset: usize,
    },

    #[error("read past end of data: offset 0x{offset:X} in a {len}-byte region")]
    Truncated { offset: usize, len: usize },

    #[error("unrecognized ROM format")]
    UnknownFormat,

    #[error("cartridge has no executable partition")]
    NoExecutablePartition,

    #[error("this NCCH is encrypted (crypto method 0x{0:02X}); Zakuro needs a decrypted dump")]
    Encrypted(u8),

    #[error("this .cia is encrypted; Zakuro needs a decrypted one")]
    EncryptedCia,

    #[error("this .cia is {0}, not a game")]
    NotAGame(&'static str),

    #[error("malformed CIA: {0}")]
    BadCia(&'static str),

    #[error("the RomFS can't be read, the dump is still partly encrypted or damaged: {0}")]
    UnreadableRomFs(String),

    #[error("the game file is cut short, {have} of the {need} MiB the game needs: copy it again, or dump it again if it is short on the PC too")]
    CutShort { have: u64, need: u64 },

    #[error("ExeFS has no .code section")]
    NoCode,

    #[error("malformed BLZ stream: {0}")]
    BadLz77(&'static str),

    #[error("malformed RomFS: {0}")]
    BadRomFs(&'static str),

    #[error("path not found in RomFS: {0}")]
    PathNotFound(String),

    #[error("section too large: {what} is {got} bytes, the limit is {max}")]
    TooLarge {
        what: &'static str,
        got: u64,
        max: u64,
    },
}

/// a ROM file read on demand, a block at a time. games run to 4 GiB and a
/// 32-bit host has no spare virtual space for a whole-file mapping (the
/// fastmem view already holds about a GiB of it), so headers, tables and
/// file data come in through pread instead and the kernel's page cache
/// does the keeping. offsets stay u64 all the way, so nothing truncates
/// on a 32-bit host.
#[derive(Debug)]
pub struct RomImage {
    path: PathBuf,
    file: std::fs::File,
    len: u64,
}

impl RomImage {
    pub fn open(path: impl AsRef<Path>) -> Result<RomImage, FsError> {
        let path = path.as_ref().to_path_buf();
        let file = std::fs::File::open(&path)?;
        let len = file.metadata()?.len();
        Ok(RomImage { path, file, len })
    }

    /// a ROM that arrived as an open file, e.g. a file descriptor from a
    /// document picker, rather than as a path.
    pub fn from_file(file: std::fs::File, path: impl AsRef<Path>) -> Result<RomImage, FsError> {
        let len = file.metadata()?.len();
        Ok(RomImage {
            path: path.as_ref().to_path_buf(),
            file,
            len,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn len(&self) -> u64 {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// reads exactly buf.len() bytes at offset, without moving the file's
    /// cursor, so concurrent readers need no lock.
    pub fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), FsError> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::FileExt;
            self.file.read_exact_at(buf, offset)?;
        }
        #[cfg(not(unix))]
        {
            self.file.read_exact_at(offset, buf)?;
        }
        Ok(())
    }

    /// len bytes at offset, checked against the image before allocating.
    pub fn read_at(&self, offset: u64, len: usize) -> Result<Vec<u8>, FsError> {
        let end = offset.checked_add(len as u64).ok_or(FsError::Truncated {
            offset: offset as usize,
            len: self.len as usize,
        })?;
        if end > self.len {
            return Err(FsError::Truncated {
                offset: offset as usize,
                len: self.len as usize,
            });
        }
        let mut out = vec![0u8; len];
        self.read_exact_at(offset, &mut out)?;
        Ok(out)
    }

    /// read_at with a ceiling, for headers and tables whose stated size
    /// comes from the file and cannot be trusted to be small.
    pub fn read_bounded(&self, offset: u64, len: u64, max: u64, what: &'static str) -> Result<Vec<u8>, FsError> {
        if len > max {
            return Err(FsError::TooLarge { what, got: len, max });
        }
        self.read_at(offset, len as usize)
    }
}

// File::read_exact_at is unix; on Windows it is seek_read.
#[cfg(windows)]
trait ReadExactAt {
    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<()>;
}

#[cfg(windows)]
impl ReadExactAt for std::fs::File {
    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<()> {
        use std::os::windows::fs::FileExt;
        self.seek_read(buf, offset)
    }
}

#[cfg(not(any(unix, windows)))]
trait ReadExactAt {
    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<()>;
}

#[cfg(not(any(unix, windows)))]
impl ReadExactAt for std::fs::File {
    fn read_exact_at(&self, _offset: u64, _buf: &mut [u8]) -> std::io::Result<()> {
        Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "pread is not available on this platform"))
    }
}

/// a loaded title, the executable NCCH of a cartridge, with its headers parsed
/// and its filesystems located.
pub struct Title {
    /// shared, since a file opened through the fs service reads through it
    /// from another thread while the title is in use.
    image: Arc<RomImage>,
    /// offset of the CXI inside the image.
    ncch_offset: u64,
    pub ncch: NcchHeader,
    pub exheader: ExHeader,
    pub exefs: ExeFs,
    exefs_offset: u64,
    pub romfs: Option<RomFs>,
    /// how long code is with the room a mod's exheader gives it, 0 without.
    room: usize,
    /// the update installed for it, whose code and exheader it runs.
    update: Option<Box<Update>>,
}

impl Title {
    pub fn load(path: impl AsRef<Path>) -> Result<Title, FsError> {
        let path = path.as_ref();
        let mut title = Title::open(path)?;
        // the update the kit built beside the game, `<name>.update.3ds`:
        // its code and exheader take the place of the game's own
        let beside = path.with_extension("update.3ds");
        if beside.is_file() {
            match Title::open(&beside) {
                Ok(update) if update.program_id() == title.program_id() & 0xFFFF_FFFF | 0x0004_000E_0000_0000 => {
                    log::info!("the game's update v{} goes over it, {}", update.ncch.version, beside.display());
                    title.attach_update(Update {
                        title_id: update.program_id(),
                        version: update.ncch.version,
                        beside: true,
                        title: update,
                    });
                }
                Ok(update) => log::warn!("{} is title {:016X}, not this game's update, left out", beside.display(), update.program_id()),
                Err(error) => log::warn!("{} could not be read, {error}, left out", beside.display()),
            }
        }
        Ok(title)
    }

    fn open(path: &Path) -> Result<Title, FsError> {
        let image = Arc::new(RomImage::open(path)?);
        // the format headers live at the start of the file: the first
        // 0x2020 bytes hold a CIA header and every magic (NCSD/NCCH at
        // 0x100), so a bounded head read decides the format.
        let head = image.read_at(0, (image.len().min(0x2020)) as usize)?;

        let ncch_offset = if Ncsd::detect(&head) {
            let ncsd = Ncsd::parse(&image.read_at(0, (image.len().min(0x200)) as usize)?)?;
            log::info!(
                "NCSD cartridge, media id {:016X}, image size {} MiB",
                ncsd.media_id,
                ncsd.image_size / (1024 * 1024)
            );
            ncsd.executable_partition()?.offset
        } else if Cia::detect(&head) {
            let cia = Cia::parse_from(&image)?;
            let (offset, _size) = cia.executable().ok_or(FsError::NoExecutablePartition)?;
            log::info!("CIA archive, title {:016X}", cia.title_id);
            offset
        } else if NcchHeader::detect(&head) {
            0
        } else {
            return Err(FsError::UnknownFormat);
        };

        Title::from_image(image, ncch_offset)
    }

    /// the title whose NCCH is at ncch_offset in image, which a game's own
    /// ROM is and a CIA's content 0, an update's, is too.
    fn from_image(image: Arc<RomImage>, ncch_offset: u64) -> Result<Title, FsError> {
        let ncch = NcchHeader::parse(&image.read_at(ncch_offset, NcchHeader::SIZE)?)?;

        if !ncch.is_decrypted() && ncch.crypto_method() != 0 {
            return Err(FsError::Encrypted(ncch.crypto_method()));
        }
        let need = ncch_offset + ncch.content_size.min(if ncch.has_romfs() { ncch.romfs_offset + ncch.romfs_size } else { ncch.exefs_offset + ncch.exefs_size });
        // the image is read with pread rather than mapped whole, its length
        // the same check on a cut-short dump
        if image.len() < need {
            return Err(FsError::CutShort { have: image.len() >> 20, need: need.div_ceil(1 << 20) });
        }

        let exheader_raw = image.read_at(ncch_offset + NcchHeader::SIZE as u64, ExHeader::HASHED_SIZE)?;
        let exheader = ExHeader::parse(&exheader_raw)?;

        let exefs_offset = ncch_offset + ncch.exefs_offset;
        let exefs = ExeFs::parse(&image.read_at(exefs_offset, exefs::HEADER_SIZE as usize)?)?;

        // a game reads its data from the RomFS, without one that reads it
        // stops on its first file
        let romfs = if ncch.has_romfs() {
            let fs = RomFs::parse_from(&image, ncch_offset + ncch.romfs_offset)
                .map_err(|error| FsError::UnreadableRomFs(error.to_string()))?;
            Some(fs)
        } else {
            None
        };

        Ok(Title {
            image,
            ncch_offset,
            ncch,
            exheader,
            exefs,
            exefs_offset,
            romfs,
            room: 0,
            update: None,
        })
    }

    /// runs the update's code and exheader from now on, and has its RomFS
    /// for the game to open besides its own.
    pub fn attach_update(&mut self, update: Update) {
        self.exheader = update.title.exheader.clone();
        self.update = Some(Box::new(update));
    }

    pub fn update(&self) -> Option<&Update> {
        self.update.as_deref()
    }

    /// where the update's RomFS is in its image and how long, while there is
    /// an update with one.
    pub fn update_romfs(&self) -> Option<(u64, u64)> {
        let update = &self.update.as_ref()?.title;
        Some((update.romfs.as_ref()?.base, update.ncch.romfs_size.saturating_sub(0x1000)))
    }

    pub fn update_image(&self) -> Option<&RomImage> {
        self.update.as_ref().map(|update| &*update.title.image)
    }

    pub fn image(&self) -> &RomImage {
        &self.image
    }

    /// the image itself, for a file the fs service reads through while the
    /// system holds the title.
    pub fn shared_image(&self) -> Arc<RomImage> {
        self.image.clone()
    }

    /// whether image is this title's own, whose blocks the frontend reads
    /// ahead; DLC contents are other images, read at their own offsets.
    pub fn is_image(&self, image: &Arc<RomImage>) -> bool {
        Arc::ptr_eq(&self.image, image)
    }

    pub fn ncch_offset(&self) -> u64 {
        self.ncch_offset
    }

    /// raw bytes of an ExeFS entry, read from the image on demand, the
    /// update's when it has the entry.
    pub fn exefs_file(&self, name: &str) -> Option<Vec<u8>> {
        if let Some(file) = self.update.as_ref().and_then(|update| update.title.exefs_file(name)) {
            return Some(file);
        }
        let entry = self.exefs.find(name)?;
        let start = self.exefs_offset + exefs::HEADER_SIZE + entry.offset;
        self.image.read_at(start, entry.size as usize).ok()
    }

    /// the executable image, decompressed if the exheader says it is BLZ'd.
    /// laid out as a mod's, it goes on in zeros to the end of .bss.
    pub fn code(&self) -> Result<Vec<u8>, FsError> {
        let raw = self.exefs_file(".code").ok_or(FsError::NoCode)?;
        let mut code = if self.exheader.compress_code { lz77::decompress(&raw)? } else { raw };
        if self.room > code.len() {
            code.resize(self.room, 0);
        }
        Ok(code)
    }

    /// lays the code out as a mod's exheader.bin says, which makes .data or
    /// .bss longer for the mod's own code. the rest of it isn't taken.
    pub fn lay_out(&mut self, exheader: &[u8]) -> Result<(), String> {
        let mod_s = ExHeader::parse(exheader).map_err(|error| error.to_string())?;
        if mod_s.program_id != self.ncch.program_id && mod_s.program_id != self.exheader.program_id {
            return Err(format!("is for title {:016X}", mod_s.program_id));
        }
        let pages = |info: &CodeSetInfo| info.num_pages as u64 * 0x1000;
        let (text, rodata, data) = (mod_s.text, mod_s.rodata, mod_s.data);
        let end = data.address as u64 + (data.size as u64 + mod_s.bss_size as u64).next_multiple_of(0x1000).max(pages(&data));
        if [text, rodata, data].iter().any(|info| info.address % 0x1000 != 0 || info.size as u64 > pages(info))
            || text.address != self.exheader.text.address
            || text.address as u64 + pages(&text) > rodata.address as u64
            || rodata.address as u64 + pages(&rodata) > data.address as u64
            || end > 0x0400_0000
        {
            return Err("lays the code out in a way it can't be".into());
        }
        self.room = (pages(&text) + pages(&rodata) + (end - data.address as u64)) as usize;
        (self.exheader.text, self.exheader.rodata, self.exheader.data) = (text, rodata, data);
        (self.exheader.bss_size, self.exheader.stack_size) = (mod_s.bss_size, mod_s.stack_size);
        Ok(())
    }

    /// whether a mod's exheader lays the code out.
    pub fn laid_out(&self) -> bool {
        self.room > 0
    }

    /// reads len bytes at offset from a RomFS file. this copies, so a
    /// runtime caller should read through the fs service instead, which
    /// already copies into guest memory.
    pub fn read_romfs(&self, file: &romfs::FileEntry, offset: u64, len: usize) -> Option<Vec<u8>> {
        let fs = self.romfs.as_ref()?;
        if offset >= file.data_size {
            return Some(Vec::new());
        }
        let avail = (file.data_size - offset) as usize;
        let len = len.min(avail);
        let start = fs.file_data_offset(file) + offset;
        self.image.read_at(start, len).ok()
    }

    pub fn program_id(&self) -> u64 {
        self.ncch.program_id
    }

    /// human-readable one-liner for the log banner.
    pub fn describe(&self) -> String {
        let update = self.update.as_ref().map(|update| format!(", updated to v{}", version_name(update.version))).unwrap_or_default();
        format!(
            "{} [{}] title={:016X} v{}{update}",
            self.exheader.title, self.ncch.product_code, self.ncch.program_id, self.ncch.version
        )
    }
}

/// a game's update, the code, exheader and data that take the place of the
/// game's own, from the update's CIA.
pub struct Update {
    pub title: Title,
    pub title_id: u64,
    pub version: u16,
    /// from `<name>.update.3ds` beside the game, which the kit builds the
    /// game's own library from, rather than from its CIA at runtime.
    pub beside: bool,
}

impl Update {
    pub fn load(path: impl AsRef<Path>) -> Result<Update, FsError> {
        let image = Arc::new(RomImage::open(path)?);
        let head = image.read_at(0, (image.len().min(0x2020)) as usize)?;
        if !Cia::detect(&head) {
            return Err(FsError::BadCia("an update comes as a CIA"));
        }
        let cia = Cia::read_from(&image)?;
        if cia.kind() != TitleKind::Update {
            return Err(FsError::BadCia("it is not an update"));
        }
        let content = cia.content(0).ok_or(FsError::NoExecutablePartition)?;
        let offset = content.offset.ok_or(FsError::NoExecutablePartition)?;
        if content.encrypted() {
            return Err(FsError::EncryptedCia);
        }
        let title = Title::from_image(image, offset)?;
        Ok(Update { title, title_id: cia.title_id, version: cia.version, beside: false })
    }
}

/// downloadable content, from its CIA: contents of data a game opens by
/// their index, each an NCCH with a RomFS, read from the image on demand.
pub struct Dlc {
    image: Arc<RomImage>,
    pub title_id: u64,
    pub version: u16,
    /// every content its TMD lists, those the file holds with a place.
    pub contents: Vec<Content>,
}

impl Dlc {
    pub fn load(path: impl AsRef<Path>) -> Result<Dlc, FsError> {
        let image = Arc::new(RomImage::open(path)?);
        let head = image.read_at(0, (image.len().min(0x2020)) as usize)?;
        if !Cia::detect(&head) {
            return Err(FsError::BadCia("DLC comes as a CIA"));
        }
        let cia = Cia::read_from(&image)?;
        if cia.kind() != TitleKind::Dlc {
            return Err(FsError::BadCia("it is not DLC"));
        }
        // a content the file holds but cannot be read is worse than none: the
        // game would open it and read noise, so the whole archive is refused
        if cia.contents.iter().any(|content| content.offset.is_some() && content.encrypted()) {
            return Err(FsError::EncryptedCia);
        }
        Ok(Dlc { image, title_id: cia.title_id, version: cia.version, contents: cia.contents })
    }

    pub fn image(&self) -> Arc<RomImage> {
        self.image.clone()
    }

    /// the content of an index, none when the TMD does not list it.
    pub fn content(&self, index: u16) -> Option<Content> {
        self.contents.iter().find(|content| content.index == index).copied()
    }

    /// where the RomFS of the content of an index lies in the image, the
    /// window a game reads it through, none when the file leaves the content
    /// out or the NCCH behind it is encrypted or has no RomFS.
    pub fn romfs(&self, index: u16) -> Option<(u64, u64)> {
        let offset = self.contents.iter().find(|content| content.index == index)?.offset?;
        let head = self.image.read_at(offset, NcchHeader::SIZE).ok()?;
        let ncch = NcchHeader::parse(&head).ok()?;
        if !ncch.has_romfs() || (!ncch.is_decrypted() && ncch.crypto_method() != 0) {
            return None;
        }
        let romfs = RomFs::parse_from(&self.image, offset + ncch.romfs_offset).ok()?;
        let end = offset + ncch.romfs_offset + ncch.romfs_size;
        Some((romfs.base, end.saturating_sub(romfs.base)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("zakuro-fs-test-{}-{name}", std::process::id()))
    }

    fn image_with(bytes: &[u8], name: &str) -> (PathBuf, RomImage) {
        let path = scratch(name);
        std::fs::write(&path, bytes).unwrap();
        let image = RomImage::open(&path).unwrap();
        (path, image)
    }

    #[test]
    fn reads_at_zero_in_the_middle_and_at_the_end() {
        let (_path, image) = image_with(b"0123456789abcdef", "reads.3ds");
        assert_eq!(image.len(), 16);
        assert_eq!(image.read_at(0, 4).unwrap(), b"0123");
        assert_eq!(image.read_at(10, 6).unwrap(), b"abcdef");
        assert_eq!(image.read_at(16, 0).unwrap(), Vec::<u8>::new());
        assert!(matches!(image.read_at(16, 1), Err(FsError::Truncated { .. })));
        assert!(matches!(image.read_at(15, 2), Err(FsError::Truncated { .. })));
        assert!(matches!(image.read_at(u64::MAX - 1, 4), Err(FsError::Truncated { .. })));
    }

    #[test]
    fn a_bounded_read_refuses_a_size_past_its_limit() {
        let (_path, image) = image_with(&[0u8; 1024], "bounded.3ds");
        assert!(matches!(
            image.read_bounded(0, 1 << 20, 1024, "a table"),
            Err(FsError::TooLarge { got, max, .. }) if got == 1 << 20 && max == 1024
        ));
        assert_eq!(image.read_bounded(0, 16, 1024, "a table").unwrap().len(), 16);
    }

    /// a sparse image past 4 GiB reads back across the 2^32 boundary,
    /// which is the offset a 32-bit host truncates if it goes through
    /// usize anywhere.
    #[cfg(unix)]
    #[test]
    fn offsets_past_4_gib_are_not_truncated() {
        use std::os::unix::fs::FileExt;
        let path = scratch("big.3ds");
        let file = std::fs::File::create(&path).unwrap();
        file.set_len(5 << 30).unwrap();
        file.write_all_at(b"low", 0xFFFF_FFF0).unwrap();
        file.write_all_at(b"high", 0x1_0000_0000).unwrap();
        drop(file);

        let image = RomImage::open(&path).unwrap();
        assert_eq!(image.len(), 5 << 30);
        assert_eq!(image.read_at(0xFFFF_FFF0, 3).unwrap(), b"low");
        assert_eq!(image.read_at(0x1_0000_0000, 4).unwrap(), b"high");
        assert_eq!(&image.read_at(0xFFFF_FFF8, 16).unwrap()[8..12], b"high");
    }

    /// a DLC's CIA of one delivered content, an NCCH whose RomFS holds one
    /// file: the archive, where the content starts and the level-3 image.
    fn dlc_cia(title_id: u64, flags: u16) -> (Vec<u8>, u64, Vec<u8>) {
        use crate::romfs_build::{build, BuildFile};
        // the TMD's own header, past the signature and its padding
        const TMD_HEADER: usize = 0x140;
        // its content records follow 64 content info records
        const RECORDS: usize = 0xC4 + 64 * 0x24;
        let level3 = build(&[BuildFile { path: "addon.bin".into(), data: vec![1, 2, 3, 4] }]);
        // the NCCH: its header, an IVFC header a page long, the level-3 image
        let romfs_offset = 0x200;
        let romfs_size = (0x1000 + level3.len()).next_multiple_of(0x200);
        let mut content = vec![0u8; romfs_offset + romfs_size];
        content[0x100..0x104].copy_from_slice(b"NCCH");
        content[0x1B0..0x1B4].copy_from_slice(&((romfs_offset / 0x200) as u32).to_le_bytes());
        content[0x1B4..0x1B8].copy_from_slice(&((romfs_size / 0x200) as u32).to_le_bytes());
        // flags[7]: decrypted, and with a RomFS
        content[0x18F] = 4;
        content[romfs_offset..romfs_offset + 4].copy_from_slice(b"IVFC");
        content[romfs_offset + 4..romfs_offset + 8].copy_from_slice(&0x0001_0000u32.to_le_bytes());
        // level 3's blocks are a page, which is where its image then starts
        content[romfs_offset + 0x0C + 2 * 0x18 + 0x10..][..4].copy_from_slice(&12u32.to_le_bytes());
        content[romfs_offset + 0x1000..romfs_offset + 0x1000 + level3.len()].copy_from_slice(&level3);

        let (certificates, ticket) = (0xA00u32, 0x350u32);
        let tmd_size = TMD_HEADER + RECORDS + 0x30;
        let tmd_offset = (0x2020u64 + certificates as u64).next_multiple_of(0x40) + ticket as u64;
        let tmd_offset = tmd_offset.next_multiple_of(0x40);
        let mut data = vec![0u8; 0x2020];
        data[..4].copy_from_slice(&0x2020u32.to_le_bytes());
        data[0x08..0x0C].copy_from_slice(&certificates.to_le_bytes());
        data[0x0C..0x10].copy_from_slice(&ticket.to_le_bytes());
        data[0x10..0x14].copy_from_slice(&(tmd_size as u32).to_le_bytes());
        // content 0 is the one the file holds
        data[0x20] = 0x80;
        data.resize(tmd_offset as usize + tmd_size, 0);
        let tmd = &mut data[tmd_offset as usize..];
        tmd[..4].copy_from_slice(&0x0001_0004u32.to_be_bytes());
        let header = &mut tmd[TMD_HEADER..];
        header[0x4C..0x54].copy_from_slice(&title_id.to_be_bytes());
        header[0x9C..0x9E].copy_from_slice(&0x0400u16.to_be_bytes());
        header[0x9E..0xA0].copy_from_slice(&1u16.to_be_bytes());
        let record = &mut header[RECORDS..];
        record[0x00..0x04].copy_from_slice(&1u32.to_be_bytes());
        record[0x06..0x08].copy_from_slice(&flags.to_be_bytes());
        record[0x08..0x10].copy_from_slice(&(content.len() as u64).to_be_bytes());

        let content_offset = (tmd_offset + tmd_size as u64).next_multiple_of(0x40);
        data.resize(content_offset as usize + content.len(), 0);
        data[content_offset as usize..].copy_from_slice(&content);
        (data, content_offset, level3)
    }

    #[test]
    fn a_dlc_content_reads_through_its_romfs() {
        let (data, content_offset, level3) = dlc_cia(0x0004_008C_0016_4800, 0);
        let path = scratch("addon.cia");
        std::fs::write(&path, &data).unwrap();
        let dlc = Dlc::load(&path).unwrap();
        assert_eq!(dlc.title_id, 0x0004_008C_0016_4800);
        assert_eq!(version_name(dlc.version), "1.0.0");

        // everything past the IVFC header, which is what a game reads
        let (offset, size) = dlc.romfs(0).expect("content 0 has a RomFS");
        assert_eq!(offset, content_offset + 0x200 + 0x1000);
        assert_eq!(size, (0x1000 + level3.len() as u64).next_multiple_of(0x200) - 0x1000);
        assert_eq!(dlc.image().read_at(offset, level3.len()).unwrap(), level3);
        // and an index its TMD does not list is simply not there
        assert_eq!(dlc.romfs(1), None);

        // a game is not DLC, and a content too encrypted to read is refused
        std::fs::write(&path, dlc_cia(0x0004_0000_0016_4800, 0).0).unwrap();
        assert!(matches!(Dlc::load(&path), Err(FsError::BadCia(_))));
        std::fs::write(&path, dlc_cia(0x0004_008C_0016_4800, 1).0).unwrap();
        assert!(matches!(Dlc::load(&path), Err(FsError::EncryptedCia)));
    }

    /// an executable NCCH: a header, an exheader with a title, an ExeFS
    /// holding .code, and a RomFS, the shape a game's CXI and an update's
    /// content both have.
    fn executable_ncch(title_id: u64, code: &[u8], title: &str) -> Vec<u8> {
        use crate::romfs_build::{build, BuildFile};
        let level3 = build(&[BuildFile { path: "data.bin".into(), data: vec![9, 8, 7] }]);
        let (exefs_offset, romfs_offset) = (0x1000, 0x2000);
        let romfs_size = (0x1000 + level3.len()).next_multiple_of(0x200);
        let mut content = vec![0u8; romfs_offset + romfs_size];
        content[0x100..0x104].copy_from_slice(b"NCCH");
        content[0x118..0x120].copy_from_slice(&title_id.to_le_bytes());
        content[0x180..0x184].copy_from_slice(&0x400u32.to_le_bytes());
        content[0x1A0..0x1A4].copy_from_slice(&((exefs_offset / 0x200) as u32).to_le_bytes());
        content[0x1A4..0x1A8].copy_from_slice(&(0x1000u32 / 0x200).to_le_bytes());
        content[0x1B0..0x1B4].copy_from_slice(&((romfs_offset / 0x200) as u32).to_le_bytes());
        content[0x1B4..0x1B8].copy_from_slice(&((romfs_size / 0x200) as u32).to_le_bytes());
        // flags[7]: decrypted, and with a RomFS
        content[0x18F] = 4;
        // the exheader: its SCI's title, its ACI's program id
        content[0x200..0x208].copy_from_slice(title.as_bytes());
        content[0x400..0x408].copy_from_slice(&title_id.to_le_bytes());
        // the ExeFS: .code as its first entry, the code past the header
        let exefs = &mut content[exefs_offset..];
        exefs[..8].copy_from_slice(b".code\0\0\0");
        exefs[0x0C..0x10].copy_from_slice(&(code.len() as u32).to_le_bytes());
        exefs[0x200..0x200 + code.len()].copy_from_slice(code);
        // the RomFS: an IVFC header a page long, then the level-3 image
        content[romfs_offset..romfs_offset + 4].copy_from_slice(b"IVFC");
        content[romfs_offset + 4..romfs_offset + 8].copy_from_slice(&0x0001_0000u32.to_le_bytes());
        content[romfs_offset + 0x0C + 2 * 0x18 + 0x10..][..4].copy_from_slice(&12u32.to_le_bytes());
        content[romfs_offset + 0x1000..romfs_offset + 0x1000 + level3.len()].copy_from_slice(&level3);
        content
    }

    /// the CIA around a title's one content, with the TMD version it asks for.
    fn cia_around(content: &[u8], title_id: u64, version: u16) -> Vec<u8> {
        const TMD_HEADER: usize = 0x140;
        const RECORDS: usize = 0xC4 + 64 * 0x24;
        let (certificates, ticket) = (0xA00u32, 0x350u32);
        let tmd_size = TMD_HEADER + RECORDS + 0x30;
        let tmd_offset = (0x2020u64 + certificates as u64).next_multiple_of(0x40) + ticket as u64;
        let tmd_offset = tmd_offset.next_multiple_of(0x40);
        let mut data = vec![0u8; 0x2020];
        data[..4].copy_from_slice(&0x2020u32.to_le_bytes());
        data[0x08..0x0C].copy_from_slice(&certificates.to_le_bytes());
        data[0x0C..0x10].copy_from_slice(&ticket.to_le_bytes());
        data[0x10..0x14].copy_from_slice(&(tmd_size as u32).to_le_bytes());
        // content 0 is the one the file holds
        data[0x20] = 0x80;
        data.resize(tmd_offset as usize + tmd_size, 0);
        let tmd = &mut data[tmd_offset as usize..];
        tmd[..4].copy_from_slice(&0x0001_0004u32.to_be_bytes());
        let header = &mut tmd[TMD_HEADER..];
        header[0x4C..0x54].copy_from_slice(&title_id.to_be_bytes());
        header[0x9C..0x9E].copy_from_slice(&version.to_be_bytes());
        header[0x9E..0xA0].copy_from_slice(&1u16.to_be_bytes());
        let record = &mut header[RECORDS..];
        record[0x08..0x10].copy_from_slice(&(content.len() as u64).to_be_bytes());
        let content_offset = (tmd_offset + tmd_size as u64).next_multiple_of(0x40);
        data.resize(content_offset as usize + content.len(), 0);
        data[content_offset as usize..].copy_from_slice(content);
        data
    }

    /// an update's CIA loads with its version and its .code, and attaches to
    /// the game it updates: the update's code and exheader are what run from
    /// then on, under the game's own id.
    #[test]
    fn an_update_loads_and_attaches_to_its_game() {
        let game_path = scratch("game.cxi");
        std::fs::write(&game_path, executable_ncch(0x0004_0000_0016_4800, b"old code", "GAMECODE")).unwrap();
        let mut title = Title::load(&game_path).unwrap();
        assert_eq!(title.exefs_file(".code").unwrap(), b"old code");
        assert!(title.update().is_none());

        let update_path = scratch("update.cia");
        let content = executable_ncch(0x0004_000E_0016_4800, b"new code", "NEWCODE!");
        std::fs::write(&update_path, cia_around(&content, 0x0004_000E_0016_4800, 0x0401)).unwrap();
        let update = Update::load(&update_path).unwrap();
        assert_eq!(update.title_id, 0x0004_000E_0016_4800);
        assert_eq!(version_name(update.version), "1.0.1");
        assert_eq!(update.title.exefs_file(".code").unwrap(), b"new code");

        title.attach_update(update);
        // the game's id stays, its code and exheader are the update's
        assert_eq!(title.program_id(), 0x0004_0000_0016_4800);
        assert_eq!(title.exheader.title, "NEWCODE!");
        assert_eq!(title.exefs_file(".code").unwrap(), b"new code");
        assert!(title.describe().contains("updated to v1.0.1"));
        // and its own RomFS is still there to read
        assert!(title.romfs.is_some());

        // a game's own CIA is not an update, and neither is DLC
        std::fs::write(&update_path, cia_around(&content, 0x0004_0000_0016_4800, 0x0401)).unwrap();
        assert!(matches!(Update::load(&update_path), Err(FsError::BadCia(_))));
        let dlc = dlc_cia(0x0004_008C_0016_4800, 0).0;
        std::fs::write(&update_path, dlc).unwrap();
        assert!(matches!(Update::load(&update_path), Err(FsError::BadCia(_))));
    }
}
