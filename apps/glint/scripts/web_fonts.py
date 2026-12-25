"""Cuts the app's own fonts down to what the phone page needs."""
import glob, os, re, subprocess, sys
d = glob.glob(os.path.expanduser('~/.cargo/registry/src/*/egui-phosphor-0.15*'))[0]
t = open(d + '/src/variants/codepoints.rs', encoding='utf8').read()
cp = dict(re.findall(r'pub const (\w+): &str = "\\u\{(\w+)\}"', t))
want = dict(user='USER', flash='FLASHLIGHT', flip='CAMERA_ROTATE', gear='SLIDERS_HORIZONTAL', hide='EYE_SLASH', hold='SNOWFLAKE', mirror='FLIP_HORIZONTAL', moon='MOON', x='X', pen='PENCIL_SIMPLE', check='CHECK', camera='CAMERA', ultra='ARROWS_OUT', tele='BINOCULARS', auto='APERTURE', pc='DESKTOP', grid='GRID_NINE', warn='WARNING_CIRCLE', qr='QR_CODE', sun='SUN')
for k, v in want.items():
    print(f"  {k}: '\\u{{{cp[v].lower()}}}',")
def cut(src, to, codes, *more):
    subprocess.check_call([sys.executable, '-m', 'fontTools.subset', src, '--unicodes=' + codes, '--flavor=woff', '--output-file=' + to, *more])
os.makedirs('web/fonts', exist_ok=True)
font = [f for f in glob.glob(d + '/**/*.ttf', recursive=True) if re.search(r'Phosphor(-Regular)?\.ttf$', f)][0]
cut(font, 'web/fonts/icons.woff', ','.join('U+' + cp[v] for v in want.values()))
for w in (500, 600, 700):
    cut(f'assets/fonts/Figtree-{w}.ttf', f'web/fonts/figtree-{w}.woff', 'U+0020-024F,U+2010-2026,U+00D7', '--layout-features=*')
