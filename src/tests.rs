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

#[test]
fn settings_migrate_and_fallback() {
    let p = Prefs::read("land=true\nclean=false\n");
    assert_eq!(p.wheel, 2);
    let p = Prefs::read(
        "wheel=9\nleft=NaN\nright=440\narchives=C:\\x=y\nfolders=D:\\manhwa\noutput=E:\\out\n",
    );
    assert_eq!(p.wheel, 5);
    assert_eq!(p.left, 210.);
    assert_eq!(p.right, 440.);
    assert_eq!(
        p.dirs,
        [
            PathBuf::from("C:\\x=y"),
            PathBuf::from("D:\\manhwa"),
            PathBuf::from("E:\\out")
        ]
    );
    let temp = tempfile::tempdir().unwrap();
    assert_eq!(
        settings::existing(&temp.path().join("삭제됨/하위")).as_deref(),
        Some(temp.path())
    );
}
#[test]
fn wheel_only_changes_line_scrolling_in_lists() {
    let mut p = Prefs::read("wheel=4");
    p.zones[0] = Rect::from_min_size(pos2(10., 10.), vec2(100., 200.));
    let event = |unit, modifiers| Event::MouseWheel {
        unit,
        modifiers,
        delta: vec2(0., -1.),
    };
    let mut events = [
        event(MouseWheelUnit::Line, Modifiers::NONE),
        event(MouseWheelUnit::Point, Modifiers::NONE),
        event(MouseWheelUnit::Line, Modifiers::CTRL),
        Event::PointerMoved(pos2(300., 200.)),
        event(MouseWheelUnit::Line, Modifiers::NONE),
    ];
    p.wheel_input(Some(pos2(25., 25.)), &mut events);
    let out: Vec<_> = events
        .iter()
        .filter_map(|e| {
            if let Event::MouseWheel { delta, .. } = e {
                Some(delta.y)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(out, [-4., -1., -1., -1.]);
}
#[test]
fn ui_drag_commit_and_cancel() -> anyhow::Result<()> {
    let temp = tempfile::tempdir()?;
    let ctx = Context::default();
    let mut app = App::new(&ctx);
    app.config = temp.path().join("settings.txt");
    app.settings.dirs = [
        temp.path().into(),
        temp.path().join("한글=폴더"),
        temp.path().join("output"),
    ];
    app.land = true;
    app.show = true;
    app.log_open = true;
    app.clean = true;
    app.settings.wheel = 3;
    app.prefs();
    let txt = fs::read_to_string(&app.config)?;
    assert_eq!(Prefs::read(&txt).dirs, app.settings.dirs);
    for k in ["show", "log", "land", "clean"] {
        assert_eq!(value(&txt, k), "true")
    }
    for i in 1..=6 {
        fs::write(temp.path().join(format!("{i}.png")), b"mock")?;
    }
    let e = scan(temp.path())?;
    app.ep.one(e.id);
    app.eps.push(e);
    app.reset_page();
    app.land = false;
    let tick = |app: &mut App, events: Vec<Event>| {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(600., 700.))),
            events,
            focused: true,
            ..Default::default()
        };
        let _ = ctx.run(raw, |ctx| {
            let pages = app.eps[0].pages.clone();
            app.snapshot = (app.ep.focus, app.show, std::sync::Arc::new(pages.clone()));
            CentralPanel::default().show(ctx, |ui| app.grid(ui, &pages));
            app.drag_frame(ctx, &pages);
        });
    };
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let a = pos2(50., 106.);
    let b = pos2(288., 106.);
    tick(&mut app, vec![]);
    for cancel in [true, false] {
        tick(&mut app, vec![Event::PointerMoved(a), button(a, true)]);
        tick(&mut app, vec![Event::PointerMoved(b)]);
        tick(&mut app, vec![Event::PointerMoved(b)]);
        assert!(app.drag.is_some());
        assert_eq!(app.eps[0].pages[0].name, "1.png");
        if cancel {
            tick(
                &mut app,
                vec![Event::Key {
                    key: Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
            );
        }
        tick(&mut app, vec![button(b, false)]);
        assert!(app.drag.is_none());
        assert_eq!(app.eps[0].pages[if cancel { 0 } else { 2 }].name, "1.png");
    }
    Ok(())
}

#[test]
fn episode_drag_and_invalid_drop() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let ctx = Context::default();
    let mut app = App::new(&ctx);
    app.config = tmp.path().join("cfg");
    for n in ["첫째", "둘째", "셋째", "넷째"] {
        let d = tmp.path().join(n);
        fs::create_dir(&d)?;
        fs::write(d.join("1.png"), b"x")?;
        app.eps.push(scan(&d)?);
    }
    app.ep.one(app.eps[0].id);
    app.ep.ids.insert(app.eps[1].id);
    app.reset_page();
    let tick = |app: &mut App, events: Vec<Event>| {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(300., 620.))),
            events,
            focused: true,
            ..Default::default()
        };
        let _ = ctx.run(raw, |ctx| {
            CentralPanel::default().show(ctx, |ui| app.episodes(ui));
            app.drag_frame(ctx, &[]);
        });
    };
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    tick(&mut app, vec![]);
    let a = pos2(56., 65.);
    for pos in [pos2(400., 260.), pos2(90., 182.)] {
        tick(&mut app, vec![Event::PointerMoved(a), button(a, true)]);
        tick(&mut app, vec![Event::PointerMoved(pos)]);
        tick(&mut app, vec![Event::PointerMoved(pos)]);
        assert_eq!(app.drag.as_ref().unwrap().group.len(), 2);
        assert_eq!(app.eps[0].name, "첫째");
        tick(&mut app, vec![button(pos, false)]);
        tick(&mut app, vec![]);
        assert!(app.drag.is_none());
    }
    assert_eq!(
        app.eps.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
        ["셋째", "넷째", "첫째", "둘째"]
    );
    Ok(())
}
