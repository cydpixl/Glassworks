//! Draws the Stow icon: a folder in two pieces of glass. `cargo run --example icon`
use image::{Rgba, RgbaImage, codecs::ico::{IcoEncoder, IcoFrame}};
type V = [f32; 2];
fn sub(a: V, b: V) -> V { [a[0]-b[0], a[1]-b[1]] }
fn dot(a: V, b: V) -> f32 { a[0]*b[0]+a[1]*b[1] }
/// convex polygon, corners rounded by r
fn poly(p: V, v: &[V], r: f32) -> f32 {
    let n = v.len();
    let lines: Vec<(V, f32)> = (0..n).map(|i| { let e = sub(v[(i+1)%n], v[i]); let l = dot(e,e).sqrt(); let nn = [e[1]/l, -e[0]/l]; (nn, dot(nn, v[i]) - r) }).collect();
    let q: Vec<V> = (0..n).map(|i| { let (a,c) = lines[(i+n-1)%n]; let (b,d) = lines[i]; let det = a[0]*b[1]-a[1]*b[0]; [(c*b[1]-a[1]*d)/det, (a[0]*d-c*b[0])/det] }).collect();
    let (mut d, mut s) = (f32::MAX, 1.0);
    let mut j = n-1;
    for i in 0..n {
        let e = sub(q[j], q[i]); let w = sub(p, q[i]);
        let k = (dot(w,e)/dot(e,e)).clamp(0.0,1.0);
        let b = [w[0]-e[0]*k, w[1]-e[1]*k];
        d = d.min(dot(b,b));
        let c = [p[1]>=q[i][1], p[1]<q[j][1], e[0]*w[1]>e[1]*w[0]];
        if c == [true;3] || c == [false;3] { s = -s; }
        j = i;
    }
    s*d.sqrt() - r
}
fn field(p: V) -> f32 {
    let bar = |x0: f32, y0: f32, x1: f32, y1: f32, r: f32| poly(p, &[[x0,y0],[x1,y0],[x1,y1],[x0,y1]], r);
    // the back of the folder with its tab, melted into one piece, and the front standing clear of it
    let (tab, back) = (bar(-0.84,-0.74,-0.10,-0.22,0.13), bar(-0.84,-0.52,0.84,-0.22,0.11));
    let k = 0.10; let h = (0.5+0.5*(back-tab)/k).clamp(0.0,1.0);
    let top = back+(tab-back)*h - k*h*(1.0-h);
    top.max(bar(-0.84,-0.74,0.84,-0.22,0.13)).min(bar(-0.84,-0.12,0.84,0.72,0.20))
}
fn mix(a: [f32;3], b: [f32;3], t: f32) -> [f32;3] { std::array::from_fn(|i| a[i]+(b[i]-a[i])*t.clamp(0.0,1.0)) }
fn ss(a: f32, b: f32, x: f32) -> f32 { let t=((x-a)/(b-a)).clamp(0.0,1.0); t*t*(3.0-2.0*t) }
fn shade(p: V, px: f32, small: bool) -> [f32; 4] {
    let d = field(p);
    let a = (0.5 - d/px).clamp(0.0, 1.0);
    if a <= 0.0 { return [0.0;4]; }
    let e = 0.004;
    let g = [(field([p[0]+e,p[1]])-field([p[0]-e,p[1]]))/(2.0*e), (field([p[0],p[1]+e])-field([p[0],p[1]-e]))/(2.0*e)];
    let bev = 0.17;
    let t = (-d/bev).clamp(0.0,1.0); let m = 1.0-t;
    let light = [-0.55,-0.83];
    let f = dot(g, light);
    // orchid at the top, deep violet at the foot, so it holds on white and on black
    let mut c = mix([0.86,0.62,0.95],[0.33,0.13,0.55], (p[1]+0.75)/1.5 + 0.12*p[0]);
    c = mix(c, [0.98,0.90,1.0], 0.55*ss(0.55,0.0,((p[0]+0.35).powi(2)+(p[1]+0.35).powi(2)).sqrt()));
    if !small {
        let film = |k: f32| 0.5+0.5*(6.2832*(t*1.5+f*0.35+k)).cos();
        let band = (-((t-0.45)/0.22).powi(2)).exp();
        for i in 0..3 { c[i] += (film([0.0,0.34,0.67][i])-0.45)*0.34*band; }
    }
    let up = f.max(0.0); let dn = (-f).max(0.0);
    c = mix(c, [1.0;3], up*m*m*0.80);
    c = mix(c, [0.20,0.06,0.36], (1.0-up)*m.powi(3)*0.55);
    c = mix(c, [1.0,0.86,0.93], dn*(-((t-0.42)/0.2).powi(2)).exp()*0.55);
    let rim = (-((d+0.018)/0.013).powi(2)).exp();
    c = mix(c, [1.0;3], rim*(0.30+0.6*up+0.3*dn));
    [c[0],c[1],c[2],a]
}
fn draw(n: u32) -> RgbaImage {
    let ss = 4;
    RgbaImage::from_fn(n, n, |x, y| {
        let mut s = [0.0f32;4];
        for i in 0..ss { for j in 0..ss {
            let q = |v: u32, k: u32| ((v as f32 + (k as f32+0.5)/ss as f32)/n as f32*2.0-1.0)*1.0;
            let c = shade([q(x,i), q(y,j)], 2.0/n as f32/ss as f32, n < 40);
            for k in 0..3 { s[k] += c[k].clamp(0.0,1.0)*c[3]; } s[3] += c[3];
        } }
        let a = s[3].max(1e-4);
        Rgba([(s[0]/a*255.0) as u8,(s[1]/a*255.0) as u8,(s[2]/a*255.0) as u8,(s[3]/(ss*ss) as f32*255.0) as u8])
    })
}
fn main() {
    draw(512).save("assets/icon-512.png").unwrap();
    draw(64).save("assets/icon-64.png").unwrap();
    let f: Vec<IcoFrame> = [16,20,24,32,40,48,64,128,256].iter().map(|&n| { let i = draw(n); IcoFrame::as_png(&i, n, n, image::ExtendedColorType::Rgba8).unwrap() }).collect();
    IcoEncoder::new(std::fs::File::create("assets/icon.ico").unwrap()).encode_images(&f).unwrap();
    // contact sheet, to judge it on light and dark at real sizes
    let mut s = RgbaImage::from_fn(900, 560, |x,_| if x < 450 { Rgba([250,250,250,255]) } else { Rgba([28,28,30,255]) });
    for (k, ox) in [(0,0i64),(1,450)] { let _ = k; let mut x = ox+20;
        image::imageops::overlay(&mut s, &draw(360), ox+45, 10);
        for n in [96u32,48,32,24,16] { image::imageops::overlay(&mut s, &draw(n), x, 420); x += n as i64+24; } }
    s.save(std::env::args().nth(1).unwrap_or("icon-sheet.png".into())).unwrap();
}
