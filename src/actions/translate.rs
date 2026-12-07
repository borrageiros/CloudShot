//! Translation models on disk and the engine that runs them: downloading a
//! pair, checking and unpacking it, loading and translating.
//!
//! Behaviour: docs/BEHAVIOUR.md § Translation. Languages, routes and the
//! manifest are in `cloudshot::model::translate`. Every function here does
//! I/O or heavy computation: call it from a worker thread.

use std::fs::{self, File};
use std::io::{self, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use cloudshot::model::translate::{self, FileKind, Language, ModelFile, Pair};
use fxtranslate::engine::Engine;
use fxtranslate::shortlist::Shortlist;
use sha2::{Digest, Sha256};

/// The models CloudShot offers, built into the binary.
const MANIFEST: &str = include_str!("../../packaging/translation/models.txt");

/// Where the release assets live, unless `CLOUDSHOT_TRANSLATION_URL` says
/// otherwise (development builds whose version has no release yet).
const RELEASE_URL: &str = "https://github.com/borrageiros/CloudShot/releases/download";

/// A model download gives up after this long in all.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(15 * 60);

/// Why a translation could not run. `Display` is for the log.
#[derive(Debug)]
pub(crate) enum TranslateError {
    /// No model exists for this direction.
    Unavailable(Pair),
    /// The download failed (network, server answer).
    Network(String),
    /// A downloaded file has the wrong size or checksum.
    Corrupt(String),
    /// The model folder cannot be written or read.
    Storage(io::Error),
    /// The engine refused the model files.
    Engine(String),
}

impl std::fmt::Display for TranslateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unavailable(pair) => write!(f, "no translation model for {}", pair.name()),
            Self::Network(e) => write!(f, "model download failed: {e}"),
            Self::Corrupt(asset) => write!(f, "downloaded model file {asset} is corrupt"),
            Self::Storage(e) => write!(f, "model folder error: {e}"),
            Self::Engine(e) => write!(f, "translation engine error: {e}"),
        }
    }
}

impl From<io::Error> for TranslateError {
    fn from(e: io::Error) -> Self {
        Self::Storage(e)
    }
}

/// Download progress of one pair, in bytes of the compressed assets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Progress {
    /// The pair being downloaded.
    pub(crate) pair: Pair,
    /// Bytes received so far.
    pub(crate) done: u64,
    /// Bytes of the whole pair.
    pub(crate) total: u64,
}

/// The manifest, parsed once. An invalid manifest (a build error) offers
/// no models.
fn manifest() -> &'static [ModelFile] {
    static FILES: OnceLock<Vec<ModelFile>> = OnceLock::new();
    FILES.get_or_init(|| {
        translate::parse_manifest(MANIFEST).unwrap_or_else(|e| {
            tracing::error!(error = %e, "translation manifest");
            Vec::new()
        })
    })
}

/// The languages that can be translated both ways: English and every
/// language with a model to and from English.
pub(crate) fn offered_languages() -> Vec<Language> {
    let has = |from, to| translate::files_for(manifest(), Pair { from, to }).is_some();
    Language::all()
        .filter(|&l| {
            l == Language::English || (has(l, Language::English) && has(Language::English, l))
        })
        .collect()
}

/// The release folder the assets are downloaded from.
fn base_url() -> String {
    std::env::var("CLOUDSHOT_TRANSLATION_URL")
        .ok()
        .filter(|u| !u.trim().is_empty())
        .unwrap_or_else(|| format!("{RELEASE_URL}/v{}", env!("CARGO_PKG_VERSION")))
}

fn pair_dir(dir: &Path, pair: Pair) -> PathBuf {
    dir.join(pair.name())
}

/// Whether every file of `pair` is on disk.
pub(crate) fn installed(dir: &Path, pair: Pair) -> bool {
    FileKind::ALL
        .iter()
        .all(|k| pair_dir(dir, pair).join(k.file_name()).is_file())
}

/// The installed pairs and the bytes each takes on disk, sorted by name.
/// Folders that are not a complete pair are ignored.
pub(crate) fn installed_pairs(dir: &Path) -> io::Result<Vec<(Pair, u64)>> {
    let entries = match fs::read_dir(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        other => other?,
    };
    let mut pairs = Vec::new();
    for entry in entries {
        let entry = entry?;
        let Some(pair) = entry.file_name().to_str().and_then(Pair::from_name) else {
            continue;
        };
        if !installed(dir, pair) {
            continue;
        }
        let size = FileKind::ALL
            .iter()
            .filter_map(|k| fs::metadata(pair_dir(dir, pair).join(k.file_name())).ok())
            .map(|m| m.len())
            .sum();
        pairs.push((pair, size));
    }
    pairs.sort_by_key(|(pair, _)| pair.name());
    Ok(pairs)
}

/// Removes the files of `pair`.
pub(crate) fn remove(dir: &Path, pair: Pair) -> io::Result<()> {
    match fs::remove_dir_all(pair_dir(dir, pair)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// Downloads every model `from` → `to` needs that is not on disk yet,
/// reporting progress per pair.
pub(crate) fn install(
    dir: &Path,
    from: Language,
    to: Language,
    progress: &mut dyn FnMut(Progress),
) -> Result<(), TranslateError> {
    for pair in translate::route(from, to) {
        if installed(dir, pair) {
            continue;
        }
        let files =
            translate::files_for(manifest(), pair).ok_or(TranslateError::Unavailable(pair))?;
        tracing::info!(pair = pair.name(), "downloading a translation model");
        let target = pair_dir(dir, pair);
        fs::create_dir_all(&target)?;
        let agent = crate::actions::https::agent(DOWNLOAD_TIMEOUT, "CloudShot");
        let total = files.iter().map(|f| f.size).sum();
        let mut done = 0;
        let base = base_url();
        for file in files {
            let url = translate::asset_url(&base, &file.asset);
            let mut on_bytes = |n: u64| {
                done += n;
                progress(Progress { pair, done, total });
            };
            download(&agent, &url, file, &target, &mut on_bytes)?;
        }
        tracing::info!(
            pair = pair.name(),
            bytes = total,
            "translation model installed"
        );
    }
    Ok(())
}

/// Downloads one asset, checks it and unpacks it into `target`. Nothing
/// is left under the final name unless the whole file checked out.
fn download(
    agent: &ureq::Agent,
    url: &str,
    file: &ModelFile,
    target: &Path,
    on_bytes: &mut dyn FnMut(u64),
) -> Result<(), TranslateError> {
    let response = agent
        .get(url)
        .call()
        .map_err(|e| TranslateError::Network(e.to_string()))?;
    if response.status() != 200 {
        return Err(TranslateError::Network(format!(
            "{url} answered {}",
            response.status()
        )));
    }
    let packed = target.join(format!("{}.part", file.asset));
    let mut out = File::create(&packed)?;
    let mut body = response.into_body().into_reader();
    let mut hasher = Sha256::new();
    let mut size = 0u64;
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = body
            .read(&mut buf)
            .map_err(|e| TranslateError::Network(e.to_string()))?;
        if n == 0 {
            break;
        }
        let chunk = buf.get(..n).unwrap_or_default();
        hasher.update(chunk);
        out.write_all(chunk)?;
        size += n as u64;
        on_bytes(n as u64);
    }
    out.flush()?;
    drop(out);
    let digest = hex(&hasher.finalize());
    finish(file, &packed, size, &digest, target)
}

/// Checks a received asset and unpacks it under its final name. The
/// packed file is removed either way.
fn finish(
    file: &ModelFile,
    packed: &Path,
    size: u64,
    digest: &str,
    target: &Path,
) -> Result<(), TranslateError> {
    if size != file.size || digest != file.sha256 {
        let _ = fs::remove_file(packed);
        return Err(TranslateError::Corrupt(file.asset.clone()));
    }
    let unpacked = target.join(file.kind.file_name());
    let tmp = unpacked.with_extension("tmp");
    let result = unpack(packed, &tmp).and_then(|()| fs::rename(&tmp, &unpacked));
    let _ = fs::remove_file(packed);
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    Ok(result?)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unpack(packed: &Path, out: &Path) -> io::Result<()> {
    let mut gz = flate2::read::GzDecoder::new(BufReader::new(File::open(packed)?));
    let mut file = File::create(out)?;
    io::copy(&mut gz, &mut file)?;
    file.flush()
}

/// Engines for every leg from one language to another.
pub(crate) struct Translator {
    legs: Vec<Engine>,
}

impl Translator {
    /// Loads the installed models `from` → `to`. A pair whose files the
    /// engine refuses is removed, so the next attempt downloads it again.
    pub(crate) fn load(dir: &Path, from: Language, to: Language) -> Result<Self, TranslateError> {
        let mut legs = Vec::new();
        for pair in translate::route(from, to) {
            let path = |k: FileKind| pair_dir(dir, pair).join(k.file_name());
            let vocab = path(FileKind::Vocab);
            let engine =
                Engine::load_mmapped(path(FileKind::Model), &vocab, &vocab).and_then(|e| {
                    let shortlist =
                        Shortlist::load(path(FileKind::Shortlist)).map_err(|e| e.to_string())?;
                    Ok(e.with_shortlist(shortlist))
                });
            match engine {
                Ok(e) => legs.push(e),
                Err(e) => {
                    tracing::warn!(pair = pair.name(), error = %e, "removing an unusable model");
                    let _ = remove(dir, pair);
                    return Err(TranslateError::Engine(e));
                }
            }
        }
        Ok(Self { legs })
    }

    /// Translates OCR text, sentence by sentence (`translate::reflow`);
    /// paragraphs come back one per line.
    pub(crate) fn translate(&self, text: &str) -> String {
        translate::reflow(text)
            .iter()
            .map(|paragraph| {
                self.legs.iter().fold(paragraph.clone(), |text, engine| {
                    engine.translate_long(&text)
                })
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Language::{English, Spanish};

    #[test]
    fn the_built_in_manifest_is_complete_and_unique() {
        let files = manifest();
        assert!(!files.is_empty(), "models.txt does not parse");
        // Every pair has its three files once, with a distinct asset name.
        let mut assets: Vec<&str> = files.iter().map(|f| f.asset.as_str()).collect();
        assets.sort_unstable();
        assets.dedup();
        assert_eq!(assets.len(), files.len(), "duplicate asset names");
        for f in files {
            assert!(
                translate::files_for(files, f.pair).is_some(),
                "{:?}",
                f.pair
            );
            assert!(
                f.pair.from == English || f.pair.to == English,
                "{:?}",
                f.pair
            );
        }
        // Any two offered languages can be translated, through English.
        let offered = offered_languages();
        assert!(offered.contains(&English) && offered.contains(&Spanish));
        for &from in &offered {
            for &to in &offered {
                for pair in translate::route(from, to) {
                    assert!(translate::files_for(files, pair).is_some(), "{pair:?}");
                }
            }
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("cloudshot-test-tr-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn gzip(bytes: &[u8]) -> Vec<u8> {
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gz.write_all(bytes).unwrap();
        gz.finish().unwrap()
    }

    fn vocab_file(packed: &[u8]) -> ModelFile {
        ModelFile {
            pair: Pair {
                from: Spanish,
                to: English,
            },
            kind: FileKind::Vocab,
            asset: "translation-es-en-vocab.spm.gz".into(),
            size: packed.len() as u64,
            sha256: hex(&Sha256::digest(packed)),
        }
    }

    #[test]
    fn a_checked_asset_is_unpacked_under_its_final_name() {
        let dir = temp_dir("ok");
        let packed_bytes = gzip(b"vocabulary");
        let file = vocab_file(&packed_bytes);
        let packed = dir.join("a.part");
        fs::write(&packed, &packed_bytes).unwrap();
        finish(&file, &packed, file.size, &file.sha256.clone(), &dir).unwrap();
        assert_eq!(fs::read(dir.join("vocab.spm")).unwrap(), b"vocabulary");
        assert!(!packed.exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_corrupt_download_leaves_nothing_behind() {
        let dir = temp_dir("corrupt");
        let file = vocab_file(&gzip(b"vocabulary"));
        let packed = dir.join("a.part");
        fs::write(&packed, b"tampered").unwrap();
        let digest = hex(&Sha256::digest(b"tampered"));
        assert!(matches!(
            finish(&file, &packed, 8, &digest, &dir),
            Err(TranslateError::Corrupt(_))
        ));
        assert!(!packed.exists());
        assert!(!dir.join("vocab.spm").exists());
        assert!(!installed(&dir, file.pair));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_pair_is_installed_once_all_its_files_are_there() {
        let dir = temp_dir("pairs");
        let pair = Pair {
            from: English,
            to: Spanish,
        };
        fs::create_dir_all(dir.join("en-es")).unwrap();
        fs::write(dir.join("en-es/model.bin"), b"12345").unwrap();
        fs::write(dir.join("en-es/vocab.spm"), b"12").unwrap();
        assert!(!installed(&dir, pair), "the shortlist is missing");
        fs::write(dir.join("en-es/lex.bin"), b"1").unwrap();
        assert!(installed(&dir, pair));
        fs::create_dir_all(dir.join("es-xx")).unwrap();
        fs::create_dir_all(dir.join("es-en")).unwrap();
        assert_eq!(installed_pairs(&dir).unwrap(), [(pair, 8)]);
        remove(&dir, pair).unwrap();
        assert!(!installed(&dir, pair));
        remove(&dir, pair).unwrap();
        assert!(installed_pairs(&dir.join("missing")).unwrap().is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn unpacking_writes_the_gzip_contents() {
        let dir = temp_dir("gz");
        let packed = dir.join("a.gz");
        fs::write(&packed, gzip(b"model bytes")).unwrap();
        unpack(&packed, &dir.join("a")).unwrap();
        assert_eq!(fs::read(dir.join("a")).unwrap(), b"model bytes");
        let _ = fs::remove_dir_all(dir);
    }
}
