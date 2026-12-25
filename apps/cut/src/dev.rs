//! Test bench. `cut --dev view=editor in=some.png out=shot.png size=1100x760 "do=wait 1;click 100 200;type hello"`
//! draws a screen into a picture without opening a window, feeding it pretend input.
//! Steps: wait s | move x y | down x y | up x y | click x y | wheel n x y | key code | ctrl code | type text | shot file.png
use crate::brain::{self, Taken};
use crate::gfx::*;
use crate::shot::{self, Img, Screen, Win};
use crate::ui::*;
use std::collections::HashMap;
use std::sync::Arc;
use windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY;

/// Timings, only when CUT_LOG names a file.
pub fn log(s: &str) {
    if let Some(f) = std::env::var_os("CUT_LOG") {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(f) {
            let _ = writeln!(f, "{s}");
        }
    }
}
struct Bench {
    view: Box<dyn View>,
    memo: Memo,
    i: Input,
    w: f32,
    h: f32,
    time: f32,
}
impl Bench {
    fn frame(&mut self, dt: f32) -> Img {
        self.time += dt;
        let (w, h) = (self.w, self.h);
        let i = core()
            .paint(w as usize, h as usize, true, |g| {
                let mut ui = Ui::new(g, &mut self.memo, self.i, w, h, dt, self.time);
                self.view.frame(&mut ui);
                ui.finish();
                g.plain();
            })
            .expect("paint");
        self.i = Input { pressed: false, released: false, right: false, double: false, wheel: 0.0, ..self.i };
        i
    }
}
pub fn run(a: &[String]) {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
    }
    let o: HashMap<&str, &str> = a.iter().filter_map(|s| s.split_once('=')).collect();
    let get = |k: &str| o.get(k).copied().unwrap_or("");
    let load = || Img::load(std::path::Path::new(get("in"))).expect("in=");
    let say = |s: String| {
        log(&s);
        println!("{s}");
    };
    say(format!("{:?}", core().families()));
    // a cut of the input: x,y,w,h
    let area = |i: &Img| {
        let n: Vec<f32> = get("area").split(',').filter_map(|x| x.parse().ok()).collect();
        if n.len() == 4 { i.crop(r(n[0], n[1], n[2], n[3])) } else { i.clone() }
    };
    let ready = |i: Img| {
        std::thread::spawn(move || {
            brain::threads_ready();
            let t = std::time::Instant::now();
            let r = brain::work(Taken { id: crate::store::new_id(), img: i, lasso: None, title: "Reel Media Player".into(), app: "echelon".into() }).expect("work");
            (r, t.elapsed())
        })
        .join()
        .unwrap()
    };
    let (mut w, mut h) = get("size").split_once('x').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))).unwrap_or((1160.0, 760.0));
    let view: Box<dyn View> = match get("view") {
        "overlay" => {
            let i = load();
            (w, h) = (i.w as f32, i.h as f32);
            Box::new(crate::overlay::Overlay::new(Screen { img: i, x: 0, y: 0 }, Win::default(), p(w / 2.0, h / 2.0)))
        }
        "toast" => {
            let (r, _) = ready(area(&load()));
            (w, h) = (crate::toast::W, crate::toast::H);
            let mut t = crate::toast::Toast::new(r.snip.id, &r.raw);
            if get("busy").is_empty() {
                (t.head, t.sub) = ("Copied".into(), format!("{} × {}", r.out.w, r.out.h));
                t.ready = Some(Arc::new(r));
            }
            Box::new(t)
        }
        "editor" => {
            let (r, _) = ready(area(&load()));
            Box::new(crate::editor::Editor::new(Arc::new(r)))
        }
        "viewer" => Box::new(crate::viewer::Viewer::new(std::path::PathBuf::from(get("in")))),
        "work" => {
            let (r, t) = ready(area(&load()));
            say(format!("{} ms, {}x{} -> {}x{}, hides {:?}\n{}", t.as_millis(), r.raw.w, r.raw.h, r.out.w, r.out.h, r.hides, r.snip.text));
            std::fs::write(get("out"), r.out.png()).expect("out=");
            return;
        }
        "snap" => {
            let i = load();
            let n: Vec<f32> = get("area").split(',').filter_map(|x| x.parse().ok()).collect();
            return say(format!("{:?}", shot::snap(&i, r(n[0], n[1], n[2], n[3]))));
        }
        "grab" => {
            let t = std::time::Instant::now();
            let s = shot::grab().expect("screen");
            return say(format!("{}x{} in {} ms, {:?}", s.img.w, s.img.h, t.elapsed().as_millis(), crate::agent::find()));
        }
        v => Box::new(crate::library::Library::new(match v {
            "bugs" => 1,
            "settings" => 2,
            _ => 0,
        })),
    };
    let mut b = Bench { view, memo: Memo::default(), i: Input { at: p(-9999.0, -9999.0), ..Default::default() }, w, h, time: 0.0 };
    b.frame(0.016);
    let settle = |b: &mut Bench, s: f32| {
        let mut img = None;
        for _ in 0..(s / 0.04) as usize + 1 {
            img = Some(b.frame(0.04));
        }
        img.unwrap()
    };
    for s in get("do").split(';').map(str::trim).filter(|s| !s.is_empty()) {
        let (cmd, arg) = s.split_once(' ').unwrap_or((s, ""));
        let n: Vec<f32> = arg.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        let at = |i: usize| p(n[i], n[i + 1]);
        match cmd {
            "wait" => drop(settle(&mut b, n[0])),
            // real time, for things done in the background
            "rest" => std::thread::sleep(std::time::Duration::from_millis(n[0] as u64)),
            "move" => b.i.at = at(0),
            "down" | "click" => {
                b.i.at = at(0);
                b.frame(0.016);
                (b.i.down, b.i.pressed) = (true, true);
                b.frame(0.016);
                if cmd == "click" {
                    (b.i.down, b.i.released) = (false, true);
                    b.frame(0.016);
                }
            }
            "up" => {
                b.i.at = at(0);
                b.frame(0.016);
                (b.i.down, b.i.released) = (false, true);
            }
            "wheel" => {
                b.i.at = at(1);
                b.i.wheel = n[0];
            }
            "key" => b.view.key(VIRTUAL_KEY(n[0] as u16), false, false),
            "ctrl" => b.view.key(VIRTUAL_KEY(n[0] as u16), true, false),
            "type" => arg.chars().for_each(|c| b.view.char(c)),
            "shot" => drop(std::fs::write(arg, settle(&mut b, 0.4).png())),
            "export" => drop(std::fs::write(arg, b.view.picture().expect("picture").png())),
            _ => say(format!("unknown step {s}")),
        }
        b.frame(0.016);
        crate::deliver(&mut |n| b.view.note(n));
    }
    if !get("out").is_empty() {
        std::fs::write(get("out"), settle(&mut b, 0.4).png()).expect("out=");
    }
}
