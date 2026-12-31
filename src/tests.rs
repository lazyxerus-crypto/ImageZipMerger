use super::*;
use std::{io::Read, time::Instant};
#[test]
fn natural_merge() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let d = tmp.path();
    for dir in ["10화", "2화"] {
        fs::create_dir(d.join(dir))?;
        for n in ["10", "2"] {
            fs::write(d.join(dir).join(format!("{n}.jpg")), format!("{dir}-{n}"))?
        }
    }
    let mut e = scan(d)?;
    assert_eq!(
        e.pages.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
        ["2화/2.jpg", "2화/10.jpg", "10화/2.jpg", "10화/10.jpg"]
    );
    e.pages[1].excluded = true;
    let id = e.pages[2].id;
    reorder(
        &mut e.pages,
        &Set::from([id]),
        |p| !p.excluded,
        |p| p.id,
        None,
        false,
    );
    assert_eq!(e.pages[0].id, id);
    assert!(e.pages[1].excluded);
    let out = d.join("test.cbz");
    export(&[e], &out, None, false, |_, _| {})?;
    let a = scan(&out)?;
    assert_eq!(a.pages.len(), 3);
    let mut bytes = vec![];
    Reader::default().copy(&a.pages[0], &mut bytes, 1024)?;
    assert_eq!(bytes, "10화-2".as_bytes());
    assert!(export(&[a.clone()], &out, None, true, |_, _| {}).is_err());
    let (same, _) = export(&[a], &out, Some(Source::new(&out)?), true, |_, _| {})?;
    assert!(same && out.is_file());
    Ok(())
}
#[test]
fn protect_sources() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let d = tmp.path();
    let p = d.join("a.jpg");
    fs::write(&p, b"original")?;
    let e = scan(d)?;
    fs::write(&p, b"changed")?;
    let out = d.join("out.zip");
    assert!(export(&[e], &out, None, true, |_, _| {}).is_err());
    assert!(p.exists() && !out.exists());
    Ok(())
}
#[test]
fn hundred() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let d = tmp.path();
    for i in 1..=100 {
        fs::write(d.join(format!("{i}.png")), [i as u8])?
    }
    let mut e = scan(d)?;
    for p in &mut e.pages[95..] {
        p.excluded = true
    }
    let out = d.join("out.zip");
    export(&[e], &out, None, false, |_, _| {})?;
    let mut z = zip::ZipArchive::new(fs::File::open(out)?)?;
    assert_eq!(z.len(), 95);
    for i in 0..95 {
        let mut b = vec![];
        z.by_index(i)?.read_to_end(&mut b)?;
        assert_eq!(b, [i as u8 + 1])
    }
    Ok(())
}
#[test]
#[ignore]
fn recycle_synthetic_only() -> anyhow::Result<()> {
    let tmp = tempfile::Builder::new().prefix("izm-test-").tempdir()?;
    let d = tmp.path();
    fs::write(d.join("izm-test-excluded.jpg"), b"test only")?;
    fs::write(d.join("izm-test-keep.jpg"), b"test only")?;
    fs::write(d.join("note.txt"), b"stay")?;
    let mut e = scan(d)?;
    e.pages[0].excluded = true;
    let source = d.join("izm-test-source.cbz");
    export(&[e.clone()], &source, None, false, |_, _| {})?;
    let out = d.join("out.zip");
    let (_, msg) = export(&[e, scan(&source)?], &out, None, true, |_, _| {})?;
    assert_eq!(fs::read_dir(d)?.count(), 2, "{msg}");
    assert!(out.exists() && d.join("note.txt").exists());
    Ok(())
}
#[test]
#[ignore]
fn bench() -> anyhow::Result<()> {
    let root = PathBuf::from(std::env::var("IZM_FIXTURES")?);
    let mut log = String::new();
    for ext in ["jpg", "webp", "avif"] {
        for _ in 0..3 {
            let mut rd = Reader::default();
            let t = Instant::now();
            let e = scan(&root.join(format!("sample-{ext}.zip")))?;
            log += &format!("{ext} list {}\n", t.elapsed().as_secs_f64() * 1000.);
            for (i, p) in e.pages.iter().take(12).enumerate() {
                let start = if i == 0 { t } else { Instant::now() };
                let im = preview::decode(&mut rd, p, true)?;
                assert_eq!(im.size[1], 1600);
                log += &format!(
                    "{ext} {} {}\n",
                    if i == 0 { "first" } else { "next" },
                    start.elapsed().as_secs_f64() * 1000.
                );
            }
        }
    }
    fs::write(root.join("rust.log"), log)?;
    for p in scan(&root.join("samples"))?.pages {
        println!("checking {}", p.name);
        preview::decode(&mut Reader::default(), &p, false)?;
    }
    Ok(())
}

#[test]
fn multi_drag_and_keys() {
    let mut ids = vec![1, 2, 3, 4, 5, 6];
    let mut s = Selection::default();
    s.one(2);
    s.click(3, Modifiers::SHIFT, &ids);
    assert_eq!(s.ids, Set::from([2, 3]));
    s.click(5, Modifiers::CTRL, &ids);
    reorder(&mut ids, &s.ids, |_| true, |x| *x, Some((6, true)), false);
    assert_eq!(ids, [1, 4, 6, 2, 3, 5]);
    reorder(&mut ids, &s.ids, |_| true, |x| *x, None, false);
    assert_eq!(ids, [1, 4, 2, 3, 5, 6]);
    reorder(&mut ids, &s.ids, |_| true, |x| *x, None, true);
    assert_eq!(ids, [1, 4, 6, 2, 3, 5]);
}
#[test]
fn ratio() {
    for land in [true, false] {
        let r = fit(Rect::from_min_size(Pos2::ZERO, vec2(444., 788.)), land);
        let a = if land {
            r.width() / r.height()
        } else {
            r.height() / r.width()
        };
        assert!((a - std::f32::consts::SQRT_2).abs() < 0.00001)
    }
}
#[test]
fn formats() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    for ext in ["bmp", "jpg", "jpeg", "tiff", "png", "gif", "webp"] {
        let im = ::image::RgbImage::from_pixel(80, 140, ::image::Rgb([80, 30, 100]));
        im.save(tmp.path().join(format!("page.{ext}")))?;
    }
    for p in scan(tmp.path())?.pages {
        assert_eq!(
            preview::decode(&mut Reader::default(), &p, false)?.size,
            [80, 140]
        );
    }
    Ok(())
}
#[test]
fn folder_benchmark() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let p = tmp.path();
    let im = ::image::RgbImage::from_pixel(720, 1018, ::image::Rgb([0, 50, 100]));
    im.save(p.join("1.png"))?;
    for i in 2..=1000 {
        fs::copy(p.join("1.png"), p.join(format!("{i}.png")))?;
    }
    let t = Instant::now();
    let e = scan(p)?;
    assert_eq!(e.pages.len(), 1000);
    println!("1000 pages: list {:?}", t.elapsed());
    preview::decode(&mut Reader::default(), &e.pages[0], true)?;
    println!("folder first {:?}", t.elapsed());
    Ok(())
}
