use anyhow::{ensure, Context, Result};
use std::{
    fs::{self, File},
    io::{self, BufReader, Read},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::SystemTime,
};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};
static IDS: AtomicU64 = AtomicU64::new(1);
pub fn id() -> u64 {
    IDS.fetch_add(1, Ordering::Relaxed)
}
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    pub path: PathBuf,
    len: u64,
    time: SystemTime,
}
impl Source {
    pub fn new(p: &Path) -> Result<Self> {
        let m = fs::symlink_metadata(p)?;
        ensure!(m.is_file(), "일반 파일이 아닙니다");
        Ok(Self {
            path: p.into(),
            len: m.len(),
            time: m.modified()?,
        })
    }
    pub fn check(&self) -> Result<()> {
        ensure!(
            &Self::new(&self.path)? == self,
            "원본 변경 감지: {}",
            self.path.display()
        );
        Ok(())
    }
}
#[derive(Clone, Debug)]
pub struct Page {
    pub id: u64,
    pub name: String,
    pub src: Arc<Source>,
    pub index: Option<usize>,
    pub excluded: bool,
}
#[derive(Clone)]
pub struct Episode {
    pub id: u64,
    pub name: String,
    pub path: PathBuf,
    pub pages: Vec<Page>,
}
#[link(name = "shlwapi")]
extern "system" {
    fn StrCmpLogicalW(a: *const u16, b: *const u16) -> i32;
}
pub fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    unsafe { StrCmpLogicalW(wide(a).as_ptr(), wide(b).as_ptr()) }
        .cmp(&0)
        .then(a.cmp(b))
}
fn ext(s: &str) -> String {
    Path::new(s)
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}
fn supported(s: &str) -> bool {
    matches!(
        ext(s).as_str(),
        "jpg" | "jpeg" | "bmp" | "gif" | "png" | "webp" | "avif" | "tif" | "tiff"
    ) && !s.starts_with("__MACOSX/")
}
pub fn scan(p: &Path) -> Result<Episode> {
    let path = fs::canonicalize(p)?;
    let folder = path.is_dir();
    let mut pages = vec![];
    let name = if folder {
        path.file_name()
    } else {
        path.file_stem()
    }
    .unwrap_or_default()
    .to_string_lossy()
    .to_string();
    if folder {
        for e in walkdir::WalkDir::new(&path).follow_links(false) {
            let e = e?;
            if !e.file_type().is_file() {
                continue;
            }
            let n = e
                .path()
                .strip_prefix(&path)?
                .to_string_lossy()
                .replace('\\', "/");
            if supported(&n) {
                pages.push(Page {
                    id: id(),
                    name: n,
                    src: Arc::new(Source::new(e.path())?),
                    index: None,
                    excluded: false,
                })
            }
        }
    } else {
        ensure!(
            matches!(ext(&name_of(&path)).as_str(), "zip" | "cbz"),
            "ZIP·CBZ 또는 폴더를 선택하세요"
        );
        let src = Arc::new(Source::new(&path)?);
        let mut z = ZipArchive::new(BufReader::new(File::open(&path)?))?;
        for i in 0..z.len() {
            let f = z.by_index(i)?;
            let n = f.name().to_owned();
            if !f.is_dir() && supported(&n) {
                pages.push(Page {
                    id: id(),
                    name: n,
                    src: src.clone(),
                    index: Some(i),
                    excluded: false,
                })
            }
        }
    }
    ensure!(!pages.is_empty(), "이미지가 없습니다");
    pages.sort_by(|a, b| {
        let parts = |s: &Page| s.name.rfind('/').map(|n| n + 1).unwrap_or(0);
        let (ad, af) = a.name.split_at(parts(a));
        let (bd, bf) = b.name.split_at(parts(b));
        natural(ad, bd).then_with(|| natural(af, bf))
    });
    Ok(Episode {
        id: id(),
        name,
        path,
        pages,
    })
}
pub fn name_of(p: &Path) -> String {
    p.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}
#[derive(Default)]
pub struct Reader(Option<(Arc<Source>, ZipArchive<BufReader<File>>)>);
impl Reader {
    pub fn copy(&mut self, p: &Page, out: &mut impl io::Write, limit: u64) -> Result<()> {
        p.src.check()?;
        if let Some(i) = p.index {
            if self.0.as_ref().is_none_or(|x| x.0 != p.src) {
                self.0 = Some((
                    p.src.clone(),
                    ZipArchive::new(BufReader::new(File::open(&p.src.path)?))?,
                ))
            }
            let mut f = self.0.as_mut().unwrap().1.by_index(i)?;
            ensure!(
                f.name() == p.name && f.size() <= limit,
                "원본 항목 변경 또는 크기 제한 초과"
            );
            let size = f.size();
            ensure!(
                io::copy(&mut f.by_ref().take(limit), out)? == size,
                "항목 크기 오류"
            );
        } else {
            ensure!(p.src.len <= limit, "크기 제한 초과");
            let mut f = File::open(&p.src.path)?;
            ensure!(io::copy(&mut f, out)? == p.src.len, "원본 크기 변경")
        }
        Ok(())
    }
}
pub fn safe(s: &str) -> String {
    s.chars()
        .take(120)
        .map(|c| {
            if c.is_control() || r#"\/:*?"<>|"#.contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect()
}
pub fn export(
    eps: &[Episode],
    dest: &Path,
    prev: Option<Source>,
    clean: bool,
    progress: impl Fn(usize, usize),
) -> Result<(bool, String)> {
    let total = eps
        .iter()
        .flat_map(|e| &e.pages)
        .filter(|p| !p.excluded)
        .count();
    ensure!(total > 0, "저장할 이미지가 없습니다");
    let mut tmp = tempfile::NamedTempFile::new_in(dest.parent().context("저장 경로 오류")?)?;
    let mut sources = std::collections::HashMap::new();
    let mut n = 0;
    {
        let mut writer = ZipWriter::new(tmp.as_file_mut());
        let mut rd = Reader::default();
        for e in eps {
            for p in &e.pages {
                sources.insert(p.src.path.clone(), p.src.clone());
                if p.excluded {
                    continue;
                }
                n += 1;
                let suffix = Path::new(&p.name)
                    .extension()
                    .unwrap_or_default()
                    .to_string_lossy();
                writer.start_file(
                    format!("{n:06}_{}.{suffix}", safe(&e.name)),
                    SimpleFileOptions::default()
                        .compression_method(zip::CompressionMethod::Stored)
                        .large_file(p.src.len > u32::MAX as u64),
                )?;
                rd.copy(p, &mut writer, u64::MAX)
                    .with_context(|| p.name.clone())?;
                progress(n, total * 2);
            }
        }
        writer.finish()?.sync_all()?;
    }
    {
        let mut z = ZipArchive::new(BufReader::new(tmp.reopen()?))?;
        ensure!(z.len() == total, "ZIP 항목 수 오류");
        for i in 0..total {
            io::copy(&mut z.by_index(i)?, &mut io::sink())?;
            progress(total + i + 1, total * 2);
        }
    }
    let original = prev.is_some() && sources.contains_key(&fs::canonicalize(dest)?);
    if let Some(old) = prev {
        old.check()?;
        tmp.persist(dest)?;
    } else {
        tmp.persist_noclobber(dest)?;
    }
    let mut note = format!("{total}장 저장 완료 · {}", name_of(dest));
    if clean {
        let output = fs::canonicalize(dest)?;
        let mut failed = vec![];
        let mut count = 0;
        for (path, s) in sources {
            if path == output || fs::canonicalize(&path).ok().as_ref() == Some(&output) {
                continue;
            }
            if s.check().is_err() || trash::delete(&path).is_err() {
                failed.push(name_of(&path))
            } else {
                count += 1
            }
        }
        note += &format!(" · 휴지통 {count}개");
        if !failed.is_empty() {
            note += &format!(" · 이동 실패 {}개: {}", failed.len(), failed.join(", "))
        }
    }
    Ok((original, note))
}
